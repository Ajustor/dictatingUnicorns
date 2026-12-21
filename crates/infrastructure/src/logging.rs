//! The log file: the published app has no console, so what it logs goes to
//! `…/dictatingUnicorns/logs/dictating-unicorns.log`, for a tester to send
//! back. Appended to, never emptied on start: the session that crashed is
//! still there after a restart. Past `MAX_SIZE`, it becomes `.old` and a new
//! one starts. Never any dictated text in it.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

/// The size at which the log is set aside.
const MAX_SIZE: u64 = 1024 * 1024;

/// Where the log is written: `…/dictatingUnicorns/logs/dictating-unicorns.log`.
pub fn log_path() -> Option<PathBuf> {
    Some(
        dirs_next::data_dir()?
            .join("dictatingUnicorns")
            .join("logs")
            .join("dictating-unicorns.log"),
    )
}

/// Opens the log at `path` for appending, creating its folder, after
/// setting it aside as `.old` if it grew past `MAX_SIZE`. Unbuffered: every
/// line is on the disk before the next instruction, even if it crashes.
pub fn open_log(path: &Path) -> std::io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_SIZE) {
        fs::rename(path, path.with_extension("log.old"))?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn the_previous_session_is_kept() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("logs").join("app.log");
        writeln!(open_log(&path).expect("opens"), "avant").expect("writes");
        writeln!(open_log(&path).expect("reopens"), "après").expect("writes");
        assert_eq!(fs::read_to_string(&path).expect("reads"), "avant\naprès\n");
    }

    #[test]
    fn a_large_log_is_set_aside() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("app.log");
        fs::write(&path, vec![b'x'; MAX_SIZE as usize + 1]).expect("writes");
        writeln!(open_log(&path).expect("opens"), "neuf").expect("writes");
        assert_eq!(fs::read_to_string(&path).expect("reads"), "neuf\n");
        assert!(dir.path().join("app.log.old").exists());
    }
}
