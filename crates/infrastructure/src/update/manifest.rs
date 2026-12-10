//! `latest.json`, published on GitHub Pages by the release workflow: read,
//! signature checked, then the asset for this install picked.
//!
//! The asset's SHA-256 comes from the manifest, so on its own it only guards
//! against a corrupted download: whoever could change the manifest could
//! change both. The workflow signs the manifest (Ed25519, key in the
//! `UPDATE_SIGNING_KEY` secret, `scripts/sign-manifest.py`) and nothing in it
//! is used before the signature checks against the public key built in.
//!
//! What is signed is a canonical payload, each field written as
//! `<byte length>:<UTF-8 bytes>\n` after a fixed header:
//!
//! ```text
//! update-manifest-v1\n
//! version, page_url, notes, <number of assets>,
//! then for each asset in order: name, url, sha256
//! ```
//!
//! Ported from browsingUnicorns (`crates/updater`); keep the payload in sync
//! with `scripts/sign-manifest.py`.

use std::fmt::Write as _;

use application::errors::UpdateError;
use aws_lc_rs::signature::{UnparsedPublicKey, ED25519};
use domain::update::Version;
use serde::Deserialize;

/// The release key's public half, hex (Ed25519, 32 bytes).
pub const UPDATE_PUBLIC_KEY: &str = include_str!("../../update-signing-key.pub");

const HEADER: &str = "update-manifest-v1\n";

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub page_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
    /// Hex Ed25519 signature of the fields above.
    #[serde(default)]
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
}

/// How this copy of the app is installed, so how it is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// The executable is replaced (a portable copy).
    ReplaceBinary,
    /// The `.msi` runs once the app has quit (installed in Program Files,
    /// which a user cannot write to).
    Msi,
}

/// The file of `kind` for this platform, if one is built.
pub fn asset_name(kind: InstallKind) -> Option<&'static str> {
    match kind {
        InstallKind::Msi => Some("dictatingUnicorns-setup.msi"),
        InstallKind::ReplaceBinary => {
            if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
                Some("dictatingUnicorns-windows-x64.exe")
            } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                Some("dictatingUnicorns-linux-x64")
            } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
                Some("dictatingUnicorns-macos-arm64")
            } else {
                None
            }
        }
    }
}

fn push_field(out: &mut String, value: &str) {
    let _ = writeln!(out, "{}:{value}", value.len());
}

/// The bytes the release workflow signs.
pub fn signed_payload(m: &Manifest) -> String {
    let mut out = String::from(HEADER);
    push_field(&mut out, &m.version);
    push_field(&mut out, &m.page_url);
    push_field(&mut out, &m.notes);
    push_field(&mut out, &m.assets.len().to_string());
    for a in &m.assets {
        push_field(&mut out, &a.name);
        push_field(&mut out, &a.url);
        push_field(&mut out, &a.sha256);
    }
    out
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().as_bytes();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let nibble = |c: u8| (c as char).to_digit(16).and_then(|d| u8::try_from(d).ok());
    s.chunks(2)
        .map(|pair| match pair {
            [high, low] => Some((nibble(*high)? << 4) | nibble(*low)?),
            _ => None,
        })
        .collect()
}

fn refused(why: &str) -> UpdateError {
    UpdateError::Refused(why.to_string())
}

/// Checks `m.signature` against `public_key_hex`.
pub fn verify(m: &Manifest, public_key_hex: &str) -> Result<(), UpdateError> {
    if m.signature.trim().is_empty() {
        return Err(refused("manifeste non signé"));
    }
    let key = decode_hex(public_key_hex).filter(|k| k.len() == 32);
    let sig = decode_hex(&m.signature).filter(|s| s.len() == 64);
    let (Some(key), Some(sig)) = (key, sig) else {
        return Err(refused("signature illisible"));
    };
    UnparsedPublicKey::new(&ED25519, key)
        .verify(signed_payload(m).as_bytes(), &sig)
        .map_err(|_| refused("signature fausse"))
}

/// The release in `text`, if newer than `current`, and its file for `kind`.
pub fn select(
    text: &str,
    public_key_hex: &str,
    current: Version,
    kind: InstallKind,
) -> Result<Option<(Version, String, Asset)>, UpdateError> {
    let manifest: Manifest =
        serde_json::from_str(text).map_err(|e| refused(&format!("manifeste illisible : {e}")))?;
    verify(&manifest, public_key_hex)?;
    let version: Version = manifest
        .version
        .parse()
        .map_err(|e: domain::update::BadVersion| refused(&e.to_string()))?;
    if version <= current {
        return Ok(None);
    }
    let wanted = asset_name(kind).ok_or_else(|| refused("aucun fichier pour ce système"))?;
    let asset = manifest
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .cloned()
        .ok_or_else(|| refused(&format!("la version {version} n'a pas de {wanted}")))?;
    Ok(Some((version, manifest.notes, asset)))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    /// A throwaway key (not the release key).
    pub fn test_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("seed")
    }

    pub fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn test_public_key_hex() -> String {
        hex(test_key().public_key().as_ref())
    }

    /// `json` with a `signature` made with [`test_key`].
    pub fn sign_json(json: &str) -> String {
        let m: Manifest = serde_json::from_str(json).expect("manifest");
        let sig = hex(test_key().sign(signed_payload(&m).as_bytes()).as_ref());
        let mut v: serde_json::Value = serde_json::from_str(json).expect("json");
        v["signature"] = sig.into();
        v.to_string()
    }

    fn manifest_json(version: &str) -> String {
        format!(
            r#"{{"version":"{version}","notes":"Nouveautés\n- F10","page_url":"https://p/","assets":[
              {{"name":"dictatingUnicorns-setup.msi","url":"https://p/a.msi","sha256":"aa"}},
              {{"name":"dictatingUnicorns-windows-x64.exe","url":"https://p/a.exe","sha256":"bb"}},
              {{"name":"dictatingUnicorns-linux-x64","url":"https://p/a","sha256":"cc"}},
              {{"name":"dictatingUnicorns-macos-arm64","url":"https://p/m","sha256":"dd"}}]}}"#
        )
    }

    fn v010() -> Version {
        Version {
            major: 0,
            minor: 1,
            patch: 0,
        }
    }

    fn pick(
        json: &str,
        kind: InstallKind,
    ) -> Result<Option<(Version, String, Asset)>, UpdateError> {
        select(json, &test_public_key_hex(), v010(), kind)
    }

    #[test]
    fn the_built_in_key_is_32_bytes() {
        assert_eq!(decode_hex(UPDATE_PUBLIC_KEY).map(|k| k.len()), Some(32));
    }

    #[test]
    fn a_newer_signed_release_picks_the_msi() {
        let (version, notes, asset) = pick(&sign_json(&manifest_json("0.2.0")), InstallKind::Msi)
            .expect("ok")
            .expect("newer");
        assert_eq!(version.to_string(), "0.2.0");
        assert_eq!(notes, "Nouveautés\n- F10");
        assert_eq!(asset.url, "https://p/a.msi");
    }

    #[test]
    fn a_portable_copy_picks_its_own_binary() {
        let picked = pick(
            &sign_json(&manifest_json("0.2.0")),
            InstallKind::ReplaceBinary,
        )
        .expect("ok")
        .map(|(_, _, a)| a.name);
        assert_eq!(picked.as_deref(), asset_name(InstallKind::ReplaceBinary));
    }

    #[test]
    fn an_older_or_equal_release_is_no_update() {
        for version in ["0.1.0", "0.0.9", "v0.1.0"] {
            assert_eq!(
                pick(&sign_json(&manifest_json(version)), InstallKind::Msi),
                Ok(None),
                "{version}"
            );
        }
    }

    #[test]
    fn an_unsigned_manifest_is_refused() {
        assert!(matches!(
            pick(&manifest_json("0.2.0"), InstallKind::Msi),
            Err(UpdateError::Refused(_))
        ));
    }

    #[test]
    fn a_changed_manifest_is_refused() {
        let signed = sign_json(&manifest_json("0.2.0"));
        let tampered = signed.replace("https://p/a.msi", "https://evil/a.msi");
        assert_ne!(signed, tampered);
        assert_eq!(
            pick(&tampered, InstallKind::Msi),
            Err(refused("signature fausse"))
        );
    }

    #[test]
    fn another_key_is_refused() {
        let signed = sign_json(&manifest_json("0.2.0"));
        let other = hex(Ed25519KeyPair::from_seed_unchecked(&[8; 32])
            .expect("seed")
            .public_key()
            .as_ref());
        assert_eq!(
            select(&signed, &other, v010(), InstallKind::Msi),
            Err(refused("signature fausse"))
        );
    }

    #[test]
    fn a_release_without_this_file_is_an_error() {
        let json = r#"{"version":"0.2.0","page_url":"https://p/","assets":[]}"#;
        assert!(matches!(
            pick(&sign_json(json), InstallKind::Msi),
            Err(UpdateError::Refused(_))
        ));
    }

    /// Signed by `scripts/sign-manifest.py` with the release key: the
    /// script and the app agree on the payload and the key.
    #[test]
    fn a_manifest_signed_by_the_release_script_checks() {
        let text = include_str!("../../tests/fixtures/signed-latest.json");
        let m: Manifest = serde_json::from_str(text).expect("manifest");
        assert_eq!(verify(&m, UPDATE_PUBLIC_KEY), Ok(()));
    }

    #[test]
    fn the_payload_matches_the_signing_script() {
        let json = r#"{"version":"1.2.0","notes":"é","page_url":"https://p/","assets":[{"name":"a","url":"https://u/a","sha256":"00"}]}"#;
        let m: Manifest = serde_json::from_str(json).expect("manifest");
        assert_eq!(
            signed_payload(&m),
            "update-manifest-v1\n5:1.2.0\n10:https://p/\n2:é\n1:1\n1:a\n11:https://u/a\n2:00\n"
        );
    }
}
