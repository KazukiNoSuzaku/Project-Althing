use std::path::{Component, Path, PathBuf};

use crate::ApiError;

/// Stores processed media files on local disk under one root directory.
/// (Later this can be swapped for object storage such as S3.)
#[derive(Debug, Clone)]
pub struct MediaStore {
    root: PathBuf,
}

impl MediaStore {
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolves a stored relative path, refusing anything that could escape
    /// the media root (`..`, absolute paths).
    fn resolve(&self, relative: &str) -> Option<PathBuf> {
        let path = Path::new(relative);
        path.components()
            .all(|c| matches!(c, Component::Normal(_)))
            .then(|| self.root.join(path))
    }

    /// Writes a file atomically: to a temporary name first, then renamed, so
    /// a crash never leaves a half-written image behind.
    pub async fn save(&self, relative: &str, bytes: Vec<u8>) -> Result<(), ApiError> {
        let path = self
            .resolve(relative)
            .ok_or_else(|| ApiError::internal("invalid media path"))?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(ApiError::internal)?;
        }
        let temp = path.with_extension("tmp");
        tokio::fs::write(&temp, bytes)
            .await
            .map_err(ApiError::internal)?;
        tokio::fs::rename(&temp, &path)
            .await
            .map_err(ApiError::internal)?;
        Ok(())
    }

    /// Best-effort delete; failures are logged, not returned.
    pub async fn remove(&self, relative: &str) {
        let Some(path) = self.resolve(relative) else {
            return;
        };
        if let Err(error) = tokio::fs::remove_file(&path).await {
            tracing::warn!(%error, path = %path.display(), "could not delete old media file");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_path_traversal() {
        let store = MediaStore::new(PathBuf::from("/srv/media"));
        assert!(store.resolve("avatars/a.webp").is_some());
        assert!(store.resolve("../etc/passwd").is_none());
        assert!(store.resolve("/etc/passwd").is_none());
    }
}
