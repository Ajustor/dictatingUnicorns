//! First launch, or another model chosen: download, check, return its path.

use std::path::PathBuf;

use domain::settings::ModelId;

use crate::errors::ModelError;
use crate::ports::ModelStore;

pub struct PrepareModel<'a> {
    pub store: &'a dyn ModelStore,
}

impl PrepareModel<'_> {
    pub fn execute(&self, model: ModelId, progress: &dyn Fn(f32)) -> Result<PathBuf, ModelError> {
        self.store.ensure(model, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::LocalModelStore;
    use std::cell::Cell;

    #[test]
    fn it_returns_the_model_path_and_reports_progress() {
        let store = LocalModelStore {
            path: PathBuf::from("models/ggml-small.bin"),
        };
        let last = Cell::new(0.0);
        let path = PrepareModel { store: &store }.execute(ModelId::Small, &|p| last.set(p));
        assert_eq!(path, Ok(PathBuf::from("models/ggml-small.bin")));
        assert_eq!(last.get(), 1.0);
    }

    struct BrokenStore;

    impl ModelStore for BrokenStore {
        fn ensure(&self, _: ModelId, _: &dyn Fn(f32)) -> Result<PathBuf, ModelError> {
            Err(ModelError::Download("hors ligne".into()))
        }
    }

    #[test]
    fn a_failed_download_is_reported() {
        let result = PrepareModel {
            store: &BrokenStore,
        }
        .execute(ModelId::Small, &|_| {});
        assert_eq!(result, Err(ModelError::Download("hors ligne".into())));
    }
}
