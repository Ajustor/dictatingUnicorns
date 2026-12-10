//! The rules of the automatic update: which version is newer, when to check,
//! when an update may be installed. No I/O: the manifest, the download and
//! the install are the infrastructure's.

use std::fmt;
use std::str::FromStr;

use thiserror::Error;

use crate::session::SessionState;

/// What the app does when a new version is out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePolicy {
    /// Downloaded and installed by itself, in effect at the next launch.
    #[default]
    Automatic,
    /// Only said: the user installs from the site.
    NotifyOnly,
    /// Never checked (a computer managed by an IT department).
    Off,
}

/// A release's version, `major.minor.patch` (a leading `v` is allowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("« {0} » n'est pas un numéro de version")]
pub struct BadVersion(pub String);

impl FromStr for Version {
    type Err = BadVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadVersion(text.to_string());
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('v').unwrap_or(trimmed);
        let mut parts = digits.split('.').map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse::<u64>().map_err(|_| bad())
            } else {
                Err(bad())
            }
        });
        let mut next = || parts.next().ok_or_else(bad)?;
        let version = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        match parts.next() {
            None => Ok(version),
            Some(_) => Err(bad()),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Seconds between two automatic checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Whether a check is due, given the time of the last one (Unix seconds).
pub fn should_check(last: Option<u64>, now: u64) -> bool {
    match last {
        None => true,
        // A time in the future (the clock went back) must not block checks.
        Some(last) => last > now || now - last > CHECK_INTERVAL_SECS,
    }
}

/// An update is installed only while nothing is dictated: never during a
/// listening, a transcription or a preview.
pub fn may_install(state: SessionState) -> bool {
    state == SessionState::Idle
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn v(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    #[rstest]
    #[case("0.1.0", v(0, 1, 0))]
    #[case("v1.12.3", v(1, 12, 3))]
    #[case(" 2.0.10\n", v(2, 0, 10))]
    fn a_version_is_read(#[case] text: &str, #[case] expected: Version) {
        assert_eq!(text.parse::<Version>(), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("1.2")]
    #[case("1.2.3.4")]
    #[case("1.x.3")]
    #[case("1.2.3-beta")]
    #[case("-1.2.3")]
    fn a_wrong_version_is_refused(#[case] text: &str) {
        assert!(text.parse::<Version>().is_err(), "{text}");
    }

    #[test]
    fn versions_compare_by_number_not_by_text() {
        assert!(v(0, 10, 0) > v(0, 9, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(0, 1, 1) > v(0, 1, 0));
    }

    #[test]
    fn a_version_is_written_back() {
        assert_eq!(v(0, 1, 2).to_string(), "0.1.2");
    }

    #[rstest]
    #[case(None, 1_000, true)]
    #[case(Some(1_000), 1_000 + 60, false)]
    #[case(Some(1_000), 1_000 + CHECK_INTERVAL_SECS + 1, true)]
    // The clock went back: a check is not blocked for good.
    #[case(Some(5_000), 1_000, true)]
    fn a_check_is_due_once_a_day(
        #[case] last: Option<u64>,
        #[case] now: u64,
        #[case] expected: bool,
    ) {
        assert_eq!(should_check(last, now), expected);
    }

    #[rstest]
    #[case(SessionState::Idle, true)]
    #[case(SessionState::Listening, false)]
    #[case(SessionState::Transcribing, false)]
    #[case(SessionState::Previewing, false)]
    fn an_update_waits_for_the_end_of_a_dictation(
        #[case] state: SessionState,
        #[case] expected: bool,
    ) {
        assert_eq!(may_install(state), expected);
    }

    #[test]
    fn updates_are_automatic_by_default() {
        assert_eq!(UpdatePolicy::default(), UpdatePolicy::Automatic);
    }
}
