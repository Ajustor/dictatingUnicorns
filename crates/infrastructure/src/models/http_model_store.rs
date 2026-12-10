//! Downloads a Whisper model once, checks its SHA-256, keeps it in the data
//! folder. After that, dictation needs no network.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use application::errors::ModelError;
use application::ports::ModelStore;
use domain::settings::ModelId;
use sha2::{Digest, Sha256};

/// A model file published by whisper.cpp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelFile {
    pub name: &'static str,
    pub size: u64,
    /// SHA-256, from Hugging Face's LFS metadata (10/12/2026).
    pub sha256: &'static str,
}

impl ModelFile {
    pub fn url(&self) -> String {
        format!(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
            self.name
        )
    }
}

/// The file of each model.
pub fn model_file(model: ModelId) -> ModelFile {
    match model {
        ModelId::Base => ModelFile {
            name: "ggml-base.bin",
            size: 147_951_465,
            sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        },
        ModelId::Small => ModelFile {
            name: "ggml-small.bin",
            size: 487_601_967,
            sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        },
        ModelId::LargeV3TurboQ5 => ModelFile {
            name: "ggml-large-v3-turbo-q5_0.bin",
            size: 574_041_195,
            sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        },
    }
}

/// Copies `source` into `destination` while hashing it, reporting progress
/// over `total` bytes; the file is kept only if its SHA-256 is `sha256`.
pub fn download_into(
    source: &mut dyn Read,
    total: u64,
    destination: &Path,
    sha256: &str,
    progress: &dyn Fn(f32),
) -> Result<(), ModelError> {
    let partial = destination.with_extension("part");
    let storage = |e: std::io::Error| ModelError::Storage(e.to_string());
    let result = (|| {
        let mut file = File::create(&partial).map_err(storage)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 1 << 16];
        let mut done: u64 = 0;
        loop {
            let read = source
                .read(&mut buffer)
                .map_err(|e| ModelError::Download(e.to_string()))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(storage)?;
            done += read as u64;
            progress((done as f64 / total.max(1) as f64).min(1.0) as f32);
        }
        file.sync_all().map_err(storage)?;
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if digest != sha256 {
            return Err(ModelError::Checksum);
        }
        Ok(())
    })();
    match result {
        Ok(()) => fs::rename(&partial, destination).map_err(storage),
        Err(error) => {
            let _ = fs::remove_file(&partial);
            Err(error)
        }
    }
}

pub struct HttpModelStore {
    folder: PathBuf,
}

impl HttpModelStore {
    /// Models in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Models in the user's data folder: `…/dictatingUnicorns/models`.
    pub fn in_data_dir() -> Option<Self> {
        Some(Self::new(
            dirs_next::data_dir()?
                .join("dictatingUnicorns")
                .join("models"),
        ))
    }
}

impl ModelStore for HttpModelStore {
    fn ensure(&self, model: ModelId, progress: &dyn Fn(f32)) -> Result<PathBuf, ModelError> {
        let file = model_file(model);
        let path = self.folder.join(file.name);
        if fs::metadata(&path).is_ok_and(|m| m.len() == file.size) {
            progress(1.0);
            return Ok(path);
        }
        fs::create_dir_all(&self.folder).map_err(|e| ModelError::Storage(e.to_string()))?;
        log::info!("téléchargement de {}", file.url());
        let response = ureq::get(&file.url())
            .call()
            .map_err(|e| ModelError::Download(e.to_string()))?;
        let mut body = response.into_body();
        let mut reader = body.with_config().limit(file.size + 1).reader();
        download_into(&mut reader, file.size, &path, file.sha256, progress)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::Cursor;

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn a_good_download_is_kept_with_its_progress() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("model.bin");
        let steps = RefCell::new(Vec::new());
        let result = download_into(
            &mut Cursor::new(b"hello".to_vec()),
            5,
            &path,
            HELLO_SHA256,
            &|p| steps.borrow_mut().push(p),
        );
        assert_eq!(result, Ok(()));
        assert_eq!(fs::read(&path).expect("model written"), b"hello");
        assert_eq!(steps.borrow().last(), Some(&1.0));
    }

    #[test]
    fn a_corrupted_download_is_refused_and_removed() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("model.bin");
        let result = download_into(
            &mut Cursor::new(b"hellO".to_vec()),
            5,
            &path,
            HELLO_SHA256,
            &|_| {},
        );
        assert_eq!(result, Err(ModelError::Checksum));
        assert!(!path.exists());
        let leftovers = fs::read_dir(dir.path()).expect("dir").count();
        assert_eq!(leftovers, 0, "no partial file left behind");
    }

    #[test]
    fn every_model_points_to_whisper_cpp() {
        for model in [ModelId::Base, ModelId::Small, ModelId::LargeV3TurboQ5] {
            let file = model_file(model);
            assert!(file
                .url()
                .starts_with("https://huggingface.co/ggerganov/whisper.cpp/"));
            assert_eq!(file.sha256.len(), 64);
        }
    }

    #[test]
    fn a_model_already_there_is_not_downloaded_again() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = model_file(ModelId::Base);
        let path = dir.path().join(file.name);
        let f = File::create(&path).expect("model file");
        f.set_len(file.size).expect("sized");
        let store = HttpModelStore::new(dir.path().to_path_buf());
        assert_eq!(store.ensure(ModelId::Base, &|_| {}), Ok(path));
    }
}
