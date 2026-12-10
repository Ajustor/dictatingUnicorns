//! Putting a verified download in place: the executable swapped
//! (`self-replace`, in effect at the next launch), or the `.msi` staged and
//! run with `msiexec /passive` once the app has quit. Ported from
//! browsingUnicorns (`crates/updater`).

use std::path::{Path, PathBuf};

use application::errors::UpdateError;
use sha2::{Digest, Sha256};

use super::manifest::InstallKind;

/// Prefix of the staging files and directories.
pub const STAGING_PREFIX: &str = "dictatingUnicorns-update";

fn install_error(e: impl std::fmt::Display) -> UpdateError {
    UpdateError::Install(e.to_string())
}

/// MSI installs live under Program Files: the installer must do the upgrade.
pub fn kind_for_location(
    exe: Option<PathBuf>,
    program_files: Option<std::ffi::OsString>,
) -> InstallKind {
    let in_program_files = exe
        .and_then(|exe| Some(exe.starts_with(program_files?)))
        .unwrap_or(false);
    if in_program_files {
        InstallKind::Msi
    } else {
        InstallKind::ReplaceBinary
    }
}

/// This copy's install kind.
pub fn install_kind() -> InstallKind {
    if cfg!(windows) {
        kind_for_location(
            std::env::current_exe().ok(),
            std::env::var_os("ProgramFiles"),
        )
    } else {
        InstallKind::ReplaceBinary
    }
}

/// `bytes` must have the SHA-256 the signed manifest gives.
pub fn verify_digest(bytes: &[u8], expected: &str) -> Result<(), UpdateError> {
    if expected.trim().is_empty() {
        return Err(UpdateError::Refused("pas d'empreinte SHA-256".into()));
    }
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(UpdateError::Refused(format!(
            "empreinte SHA-256 fausse ({actual} au lieu de {expected})"
        )))
    }
}

/// Writes the `.msi` into a new private directory that outlives the app, so
/// `msiexec` reads it after the app has quit. `parent`: the system's temp
/// directory when `None`.
pub fn stage_msi(name: &str, bytes: &[u8], parent: Option<&Path>) -> Result<PathBuf, UpdateError> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(STAGING_PREFIX);
    let dir = match parent {
        Some(parent) => builder.tempdir_in(parent),
        None => builder.tempdir(),
    }
    .map_err(install_error)?;
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).map_err(install_error)?;
    let _kept = dir.keep();
    Ok(path)
}

/// Swaps the running executable for `bytes`, written first next to it so
/// the swap stays on one disk.
pub fn replace_binary(bytes: &[u8]) -> Result<(), UpdateError> {
    use std::io::Write;

    let dir = std::env::current_exe()
        .map_err(install_error)?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| install_error("dossier de l'application introuvable"))?;
    let mut file = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempfile_in(&dir)
        .map_err(install_error)?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(install_error)?;
    let path = file.into_temp_path();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .map_err(install_error)?;
    }
    self_replace::self_replace(&path).map_err(install_error)
}

/// Runs the staged `.msi` once the app is gone, then starts the new
/// version. `/passive` shows a progress bar and asks for the
/// administrator's rights; `MajorUpgrade` removes the old version.
pub fn run_msi_then_relaunch(msi: &Path) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(powershell_exe());
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden"])
        .arg("-EncodedCommand")
        .arg(encode_powershell_command(&msi_relaunch_script(msi, &exe)));
    detached(&mut cmd);
    cmd.spawn().map(|_| ())
}

/// Windows PowerShell by its full path: `PATH` may be broken.
fn powershell_exe() -> PathBuf {
    let root =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let exe = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if exe.is_file() {
        exe
    } else {
        PathBuf::from("powershell.exe")
    }
}

/// No handles inherited, and on Windows no console window.
fn detached(cmd: &mut std::process::Command) {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// PowerShell that installs `msi` and, on success, starts `exe`.
pub fn msi_relaunch_script(msi: &Path, exe: &Path) -> String {
    let literal = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let arg = |p: &Path| format!("'\"{}\"'", p.display().to_string().replace('\'', "''"));
    format!(
        "$p = Start-Process -FilePath 'msiexec.exe' -ArgumentList '/i',{msi},'/passive' -Wait -PassThru\n\
         # 3010: success, reboot required\n\
         if ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010) {{ Start-Process -FilePath {exe} }}\n",
        msi = arg(msi),
        exe = literal(exe),
    )
}

/// `script` for `powershell -EncodedCommand`: base64 of UTF-16LE.
pub fn encode_powershell_command(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> (18 - 6 * i)) & 0x3f) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_files_means_an_msi_install() {
        // Paths read the same on every system the tests run on.
        let pf = Some(std::ffi::OsString::from("/programs"));
        assert_eq!(
            kind_for_location(
                Some(PathBuf::from("/programs/dictatingUnicorns/a.exe")),
                pf.clone()
            ),
            InstallKind::Msi
        );
        assert_eq!(
            kind_for_location(Some(PathBuf::from("/home/x/a.exe")), pf),
            InstallKind::ReplaceBinary
        );
        assert_eq!(kind_for_location(None, None), InstallKind::ReplaceBinary);
    }

    #[test]
    fn the_digest_must_match() {
        // SHA-256 of "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(verify_digest(b"abc", abc), Ok(()));
        assert_eq!(verify_digest(b"abc", &abc.to_uppercase()), Ok(()));
        assert!(matches!(
            verify_digest(b"abd", abc),
            Err(UpdateError::Refused(_))
        ));
        assert!(matches!(
            verify_digest(b"abc", ""),
            Err(UpdateError::Refused(_))
        ));
    }

    #[test]
    fn the_msi_is_staged_in_its_own_directory() {
        let parent = tempfile::tempdir().expect("temp");
        let msi = stage_msi("x.msi", b"msi", Some(parent.path())).expect("staged");
        assert_eq!(std::fs::read(&msi).expect("read"), b"msi");
        let dir = msi.parent().expect("dir");
        assert_ne!(dir, parent.path());
        assert!(dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(STAGING_PREFIX)));
    }

    #[test]
    fn the_script_quotes_paths() {
        let script = msi_relaunch_script(
            Path::new(r"C:\Temp\it's\a.msi"),
            Path::new(r"C:\Program Files\d\d.exe"),
        );
        assert!(script.contains(r#"'"C:\Temp\it''s\a.msi"'"#), "{script}");
        assert!(script.contains(r"'C:\Program Files\d\d.exe'"), "{script}");
    }

    #[test]
    fn the_script_is_base64_utf16le() {
        // "a" is 61 00 in UTF-16LE.
        assert_eq!(encode_powershell_command("a"), "YQA=");
        assert_eq!(encode_powershell_command("ab"), "YQBiAA==");
    }
}
