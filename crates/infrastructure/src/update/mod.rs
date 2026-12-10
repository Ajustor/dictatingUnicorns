//! `Updates` with the release site: `latest.json` and the files published on
//! GitHub Pages by the release workflow.

pub mod install;
pub mod manifest;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use application::errors::UpdateError;
use application::ports::{Applied, Release, Updates};
use domain::update::Version;

use install::{install_kind, replace_binary, stage_msi, verify_digest};
use manifest::{Asset, InstallKind, UPDATE_PUBLIC_KEY};

/// Where the release workflow publishes the manifest.
pub const MANIFEST_URL: &str = "https://ajustor.github.io/dictatingUnicorns/latest.json";

/// Replaces [`MANIFEST_URL`] (to try an update against a local site); the
/// signature is checked all the same.
pub const MANIFEST_URL_VARIABLE: &str = "DICTATING_UNICORNS_UPDATE_URL";

/// A guard against a runaway download.
const MAX_ASSET_BYTES: u64 = 256 * 1024 * 1024;

/// The `.msi` to run when the app quits, shared with the app.
#[derive(Debug, Clone, Default)]
pub struct PendingMsi(Arc<Mutex<Option<PathBuf>>>);

impl PendingMsi {
    fn set(&self, msi: PathBuf) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(msi);
    }

    /// Whether an installer waits for the app to quit.
    pub fn is_waiting(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Starts the installer if an update is waiting; to call as the app quits.
    pub fn run_on_quit(&self) {
        let msi = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(msi) = msi {
            log::info!("mise à jour : {}", msi.display());
            if let Err(e) = install::run_msi_then_relaunch(&msi) {
                log::error!("l'installateur n'a pas démarré : {e}");
            }
        }
    }
}

pub struct PagesUpdates {
    manifest_url: String,
    current: Version,
    kind: InstallKind,
    pending: PendingMsi,
    /// The file of the release found by `latest`.
    asset: Option<Asset>,
    downloaded: Option<Vec<u8>>,
}

impl PagesUpdates {
    /// `current`: this build's version (`CARGO_PKG_VERSION`).
    pub fn new(current: Version, pending: PendingMsi) -> Self {
        Self {
            manifest_url: std::env::var(MANIFEST_URL_VARIABLE)
                .unwrap_or_else(|_| MANIFEST_URL.to_string()),
            current,
            kind: install_kind(),
            pending,
            asset: None,
            downloaded: None,
        }
    }

    fn agent(timeout: Duration) -> ureq::Agent {
        ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    // The system's certificates: works behind a company proxy.
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(timeout))
            .build()
            .new_agent()
    }

    fn get(
        &self,
        url: &str,
        timeout: Duration,
    ) -> Result<ureq::http::Response<ureq::Body>, UpdateError> {
        Self::agent(timeout)
            .get(url)
            .header("User-Agent", format!("dictatingUnicorns/{}", self.current))
            .call()
            .map_err(|e| UpdateError::Network(e.to_string()))
    }
}

impl Updates for PagesUpdates {
    fn latest(&mut self) -> Result<Option<Release>, UpdateError> {
        let text = self
            .get(&self.manifest_url, Duration::from_secs(30))?
            .body_mut()
            .read_to_string()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        let found = manifest::select(&text, UPDATE_PUBLIC_KEY, self.current, self.kind)?;
        Ok(found.map(|(version, notes, asset)| {
            self.asset = Some(asset);
            Release { version, notes }
        }))
    }

    fn download(&mut self, release: &Release) -> Result<(), UpdateError> {
        let asset = self.asset.clone().ok_or_else(|| {
            UpdateError::Install(format!("{} : rien à télécharger", release.version))
        })?;
        let bytes = self
            .get(&asset.url, Duration::from_secs(10 * 60))?
            .body_mut()
            .with_config()
            .limit(MAX_ASSET_BYTES)
            .read_to_vec()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        verify_digest(&bytes, &asset.sha256)?;
        self.downloaded = Some(bytes);
        Ok(())
    }

    fn install(&mut self) -> Result<Applied, UpdateError> {
        let bytes = self
            .downloaded
            .take()
            .ok_or_else(|| UpdateError::Install("rien de téléchargé".into()))?;
        match self.kind {
            InstallKind::ReplaceBinary => {
                replace_binary(&bytes)?;
                Ok(Applied::NextLaunch)
            }
            InstallKind::Msi => {
                let name = manifest::asset_name(InstallKind::Msi).unwrap_or("setup.msi");
                self.pending.set(stage_msi(name, &bytes, None)?);
                Ok(Applied::OnQuit)
            }
        }
    }
}
