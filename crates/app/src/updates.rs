//! The update thread: checks at launch then every day, installs only while
//! nothing is dictated, and tells the window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use application::ports::Applied;
use application::use_cases::check_for_update::{CheckForUpdate, UpdateOutcome};
use crossbeam_channel::{Receiver, Sender};
use domain::update::{should_check, UpdatePolicy, Version};
use infrastructure::update::{PagesUpdates, PendingMsi};
use presentation::update_news::UpdateNews;

/// Lets the model load and the first dictation start before checking.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
/// How often the thread wakes to see if a check is due.
const NAP: Duration = Duration::from_secs(60);
/// How often an install waiting for the end of a dictation looks again.
const IDLE_POLL: Duration = Duration::from_secs(2);

/// Shared with the window: the policy (settings may change it) and whether
/// a dictation is going on.
#[derive(Clone)]
pub struct UpdateControl {
    pub policy: Arc<Mutex<UpdatePolicy>>,
    pub idle: Arc<AtomicBool>,
    pub pending: PendingMsi,
}

impl UpdateControl {
    pub fn set_policy(&self, policy: UpdatePolicy) {
        *self.policy.lock().unwrap_or_else(PoisonError::into_inner) = policy;
    }

    fn policy(&self) -> UpdatePolicy {
        *self.policy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Starts the thread; the news arrive on the returned channel.
pub fn start(
    policy: UpdatePolicy,
    repaint: impl Fn() + Send + 'static,
) -> (UpdateControl, Receiver<UpdateNews>) {
    let control = UpdateControl {
        policy: Arc::new(Mutex::new(policy)),
        idle: Arc::new(AtomicBool::new(true)),
        pending: PendingMsi::default(),
    };
    let (news_tx, news_rx) = crossbeam_channel::unbounded();
    let thread_control = control.clone();
    let spawned = thread::Builder::new()
        .name("updates".into())
        .spawn(move || run(&thread_control, &news_tx, &repaint));
    if let Err(e) = spawned {
        log::error!("mises à jour : le fil n'a pas démarré : {e}");
    }
    (control, news_rx)
}

fn run(control: &UpdateControl, news: &Sender<UpdateNews>, repaint: &dyn Fn()) {
    let current: Version = match env!("CARGO_PKG_VERSION").parse() {
        Ok(version) => version,
        Err(e) => {
            log::error!("mises à jour : {e}");
            return;
        }
    };
    let mut updates = PagesUpdates::new(current, control.pending.clone());
    thread::sleep(FIRST_CHECK_DELAY);
    let mut last: Option<u64> = None;
    loop {
        if should_check(last, now()) {
            last = Some(now());
            let idle = || control.idle.load(Ordering::Relaxed);
            let wait = || thread::sleep(IDLE_POLL);
            let outcome = CheckForUpdate {
                updates: &mut updates,
                policy: control.policy(),
                idle: &idle,
                wait: &wait,
            }
            .execute();
            let told = match outcome {
                Ok(UpdateOutcome::Off) => None,
                Ok(UpdateOutcome::UpToDate) => {
                    log::info!("mises à jour : {current} est la dernière version");
                    None
                }
                Ok(UpdateOutcome::Available(release)) => {
                    Some(UpdateNews::Available(release.version))
                }
                Ok(UpdateOutcome::Installed(release, Applied::NextLaunch)) => {
                    Some(UpdateNews::NextLaunch(release.version))
                }
                Ok(UpdateOutcome::Installed(release, Applied::OnQuit)) => {
                    Some(UpdateNews::OnQuit(release.version))
                }
                // Not worth troubling the user: tried again tomorrow.
                Err(e) => {
                    log::warn!("mises à jour : {e}");
                    None
                }
            };
            if let Some(told) = told {
                log::info!("mises à jour : {}", told.text());
                let _ = news.send(told);
                repaint();
                // Installed: nothing more until the next launch.
                if !matches!(told, UpdateNews::Available(_)) {
                    return;
                }
            }
        }
        thread::sleep(NAP);
    }
}
