//! Checks for a new version and, if the policy says so, installs it once no
//! dictation is going on.

use domain::update::UpdatePolicy;

use crate::errors::UpdateError;
use crate::ports::{Applied, Release, Updates};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Updates are off: nothing was asked.
    Off,
    UpToDate,
    /// Told only (policy `NotifyOnly`).
    Available(Release),
    Installed(Release, Applied),
}

pub struct CheckForUpdate<'a> {
    pub updates: &'a mut dyn Updates,
    pub policy: UpdatePolicy,
    /// Whether no dictation is going on now.
    pub idle: &'a dyn Fn() -> bool,
    /// Called between two looks at `idle` (sleeps, in the app).
    pub wait: &'a dyn Fn(),
}

impl CheckForUpdate<'_> {
    pub fn execute(&mut self) -> Result<UpdateOutcome, UpdateError> {
        if self.policy == UpdatePolicy::Off {
            return Ok(UpdateOutcome::Off);
        }
        let Some(release) = self.updates.latest()? else {
            return Ok(UpdateOutcome::UpToDate);
        };
        if self.policy == UpdatePolicy::NotifyOnly {
            return Ok(UpdateOutcome::Available(release));
        }
        self.updates.download(&release)?;
        while !(self.idle)() {
            (self.wait)();
        }
        let applied = self.updates.install()?;
        Ok(UpdateOutcome::Installed(release, applied))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeUpdates, UpdateCall};
    use domain::update::Version;
    use std::cell::Cell;

    fn release() -> Release {
        Release {
            version: Version {
                major: 0,
                minor: 2,
                patch: 0,
            },
            notes: "Nouveautés".into(),
        }
    }

    fn run(updates: &mut FakeUpdates, policy: UpdatePolicy) -> Result<UpdateOutcome, UpdateError> {
        CheckForUpdate {
            updates,
            policy,
            idle: &|| true,
            wait: &|| {},
        }
        .execute()
    }

    #[test]
    fn nothing_is_asked_when_updates_are_off() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(run(&mut updates, UpdatePolicy::Off), Ok(UpdateOutcome::Off));
        assert!(calls.all().is_empty());
    }

    #[test]
    fn an_up_to_date_app_downloads_nothing() {
        let (mut updates, calls) = FakeUpdates::new(None);
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Ok(UpdateOutcome::UpToDate)
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn notify_only_tells_without_downloading() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::NotifyOnly),
            Ok(UpdateOutcome::Available(release()))
        );
        assert_eq!(calls.all(), vec![UpdateCall::Latest]);
    }

    #[test]
    fn automatic_downloads_then_installs() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Ok(UpdateOutcome::Installed(release(), Applied::NextLaunch))
        );
        assert_eq!(
            calls.all(),
            vec![
                UpdateCall::Latest,
                UpdateCall::Download(release()),
                UpdateCall::Install
            ]
        );
    }

    #[test]
    fn the_install_waits_for_the_dictation_to_end() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        let busy_looks = Cell::new(3_u32);
        let waits = Cell::new(0);
        let idle = || {
            let left = busy_looks.get();
            busy_looks.set(left.saturating_sub(1));
            // While dictating, nothing is installed yet.
            if left > 0 {
                assert!(!calls.all().contains(&UpdateCall::Install));
            }
            left == 0
        };
        let wait = || waits.set(waits.get() + 1);
        let outcome = CheckForUpdate {
            updates: &mut updates,
            policy: UpdatePolicy::Automatic,
            idle: &idle,
            wait: &wait,
        }
        .execute();
        assert_eq!(
            outcome,
            Ok(UpdateOutcome::Installed(release(), Applied::NextLaunch))
        );
        assert_eq!(waits.get(), 3);
    }

    #[test]
    fn a_refused_download_is_never_installed() {
        let (mut updates, calls) = FakeUpdates::new(Some(release()));
        updates.refuse_download = Some(UpdateError::Refused("SHA-256 faux".into()));
        assert_eq!(
            run(&mut updates, UpdatePolicy::Automatic),
            Err(UpdateError::Refused("SHA-256 faux".into()))
        );
        assert!(!calls.all().contains(&UpdateCall::Install));
    }
}
