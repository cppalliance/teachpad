//! Sync immutable files first, then atomically switch the local catalog.
//! A development folder is read-only and never constructs a network client.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use sha2::{Digest as _, Sha256};

use super::release::{Catalog, INVALID, Listing, Release};
use crate::LessonPack;

const MANIFEST: &str = "manifest.json";
const MANIFEST_LIMIT: u64 = 1024 * 1024;
const COVER_LIMIT: u64 = 4 * 1024 * 1024;

pub(super) struct Store {
    folder: Option<PathBuf>,
    remote: Option<Release>,
}

impl Store {
    pub(super) fn new(local: Option<&Path>) -> Self {
        if let Some(folder) = local {
            return Self {
                folder: Some(folder.to_owned()),
                remote: None,
            };
        }
        Self {
            folder: dirs::data_local_dir().map(|dir| dir.join("TeachPad").join("lessons")),
            remote: Some(Release::github()),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(folder: &Path, base: String) -> Self {
        Self {
            folder: Some(folder.to_owned()),
            remote: Some(Release::fixture(base)),
        }
    }

    fn folder(&self) -> Result<&Path, StatusCode> {
        self.folder
            .as_deref()
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)
    }

    fn archive_path(&self, item: &Listing) -> Result<PathBuf, StatusCode> {
        let folder = self.folder()?;
        Ok(if self.remote.is_some() {
            folder.join(format!("{}.teachpad", item.sha256))
        } else {
            folder.join(&item.archive)
        })
    }

    fn cover_path(&self, item: &Listing) -> Result<PathBuf, StatusCode> {
        let folder = self.folder()?;
        Ok(if self.remote.is_some() {
            folder.join(format!("{}.cover", item.cover_sha256))
        } else {
            folder.join(&item.cover)
        })
    }

    pub(super) async fn sync(&self) -> Result<Catalog, StatusCode> {
        let path = self.folder()?.join(MANIFEST);
        let previous = read(path, MANIFEST_LIMIT)
            .await
            .and_then(|bytes| Catalog::parse(&bytes));
        let Some(remote) = &self.remote else {
            let local = previous?;
            self.verify(&local).await?;
            return Ok(local);
        };

        match self.refresh(remote, previous.as_ref().ok()).await {
            Ok(catalog) => Ok(catalog),
            Err(error) => {
                tracing::warn!(%error, "could not sync lessons, checking local library");
                let mut cached = previous.map_err(|_| error)?;
                self.verify(&cached).await?;
                cached.offline = true;
                Ok(cached)
            }
        }
    }

    async fn verify(&self, catalog: &Catalog) -> Result<(), StatusCode> {
        for row in &catalog.lessons {
            self.lesson(row.clone()).await?;
            self.cover(row).await?;
        }
        Ok(())
    }

    async fn refresh(
        &self,
        remote: &Release,
        previous: Option<&Catalog>,
    ) -> Result<Catalog, StatusCode> {
        let bytes = remote.download(MANIFEST, MANIFEST_LIMIT, 20).await?;
        let mut catalog = Catalog::parse(&bytes)?;
        for row in &mut catalog.lessons {
            // Never downgrade a lesson because a mirror serves an old manifest.
            // Equal timestamps can still have different bytes after a rebuild.
            if let Some(newer) = previous.and_then(|old| {
                old.lessons
                    .iter()
                    .find(|old| old.id == row.id && old.updated_at > row.updated_at)
            }) {
                row.clone_from(newer);
            }
            if self.lesson(row.clone()).await.is_err() {
                let bytes = remote.download(&row.archive, row.bytes, 180).await?;
                let item = row.clone();
                let bytes = tokio::task::spawn_blocking(move || {
                    item.unpack(&bytes)?;
                    Ok::<_, StatusCode>(bytes)
                })
                .await
                .map_err(|_| INVALID)??;
                save(self.archive_path(row)?, bytes).await?;
            }
            if self.cover(row).await.is_err() {
                let bytes = remote.download(&row.cover, COVER_LIMIT, 30).await?;
                check_cover(row, &bytes)?;
                save(self.cover_path(row)?, bytes).await?;
            }
        }
        let data = serde_json::to_vec(&catalog).map_err(|_| INVALID)?;
        save(self.folder()?.join(MANIFEST), data).await?;
        Ok(catalog)
    }

    pub(super) async fn cover(&self, row: &Listing) -> Result<Vec<u8>, StatusCode> {
        let bytes = read(self.cover_path(row)?, COVER_LIMIT).await?;
        check_cover(row, &bytes)?;
        Ok(bytes)
    }

    pub(super) async fn lesson(&self, row: Listing) -> Result<LessonPack, StatusCode> {
        let bytes = read(self.archive_path(&row)?, row.bytes).await?;
        tokio::task::spawn_blocking(move || row.unpack(&bytes))
            .await
            .map_err(|_| INVALID)?
    }
}

fn check_cover(row: &Listing, bytes: &[u8]) -> Result<(), StatusCode> {
    if bytes.is_empty() || format!("{:x}", Sha256::digest(bytes)) != row.cover_sha256 {
        return Err(INVALID);
    }
    Ok(())
}

async fn read(path: PathBuf, limit: u64) -> Result<Vec<u8>, StatusCode> {
    tokio::task::spawn_blocking(move || {
        let mut bytes = Vec::new();
        let file = std::fs::File::open(path).map_err(|_| INVALID)?;
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > limit {
            return Err(INVALID);
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| INVALID)?
}

async fn save(path: PathBuf, data: Vec<u8>) -> Result<(), StatusCode> {
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let folder = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    })
    .await
    .map_err(|_| INVALID)?
    .map_err(|error| {
        tracing::warn!(%error, "cannot save local lesson files");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}
