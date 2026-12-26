//! Only fixed GitHub release assets can become lessons.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::time::Duration;

use axum::http::StatusCode;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::{LessonPack, pack};

const ASSETS: &str = "https://github.com/cppalliance/teachpad-lessons/releases/download/catalog";
pub(super) const INVALID: StatusCode = StatusCode::BAD_GATEWAY;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Catalog {
    #[serde(default, skip_deserializing)]
    pub(super) offline: bool,
    pub(super) lessons: Vec<Listing>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listing {
    pub(super) id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(super) updated_at: time::OffsetDateTime,
    title: String,
    summary: String,
    author: String,
    level: String,
    estimated_minutes: u32,
    style: String,
    accent: String,
    pub(super) cover: String,
    pub(super) archive: String,
    pub(super) bytes: u64,
    pub(super) cover_sha256: String,
    sha1: String,
    pub(super) sha256: String,
}

impl Catalog {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, StatusCode> {
        let catalog: Catalog = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        let mut ids = BTreeSet::new();
        let mut digests = BTreeSet::new();
        for row in &catalog.lessons {
            if !row.valid() || !ids.insert(&row.id) || !digests.insert(&row.sha256) {
                return Err(INVALID);
            }
        }
        Ok(catalog)
    }
}

fn digest(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn filename(value: &str) -> bool {
    !value.starts_with('.')
        && value.len() <= 240
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

impl Listing {
    pub(super) fn cover_type(&self) -> Option<&'static str> {
        match self.cover.rsplit_once('.')?.1 {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "webp" => Some("image/webp"),
            "png" => Some("image/png"),
            _ => None,
        }
    }

    fn valid(&self) -> bool {
        filename(&self.archive)
            && self.archive.ends_with(".teachpad")
            && filename(&self.cover)
            && self.cover_type().is_some()
            && digest(&self.sha256, 64)
            && digest(&self.cover_sha256, 64)
            && digest(&self.sha1, 40)
            && (1..=pack::BUDGET).contains(&self.bytes)
            && !self.id.trim().is_empty()
            && !self.title.trim().is_empty()
            && !self.author.trim().is_empty()
            && self.estimated_minutes > 0
            && matches!(self.style.as_str(), "serif" | "sans" | "mono")
            && self.accent.len() == 7
            && self.accent.starts_with('#')
            && self.accent[1..].bytes().all(|b| b.is_ascii_hexdigit())
    }

    pub(super) fn unpack(&self, bytes: &[u8]) -> Result<LessonPack, StatusCode> {
        if bytes.len() as u64 != self.bytes
            || format!("{:x}", Sha1::digest(bytes)) != self.sha1
            || format!("{:x}", Sha256::digest(bytes)) != self.sha256
        {
            return Err(INVALID);
        }
        let lesson = LessonPack::read(Cursor::new(bytes)).map_err(|_| INVALID)?;
        if lesson.id() != Some(self.id.as_str()) || lesson.title() != self.title {
            return Err(INVALID);
        }
        Ok(lesson)
    }
}

pub(super) struct Release {
    base: String,
    client: Result<Client, reqwest::Error>,
}

impl Release {
    pub(super) fn github() -> Self {
        Self {
            base: ASSETS.to_owned(),
            client: Client::builder()
                .https_only(true)
                .user_agent(concat!("TeachPad/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(10))
                .build(),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(base: String) -> Self {
        Self {
            base,
            client: Client::builder().no_proxy().build(),
        }
    }

    pub(super) async fn download(
        &self,
        name: &str,
        limit: u64,
        seconds: u64,
    ) -> Result<Vec<u8>, StatusCode> {
        let client = self.client.as_ref().map_err(|_| INVALID)?;
        let mut response = client
            .get(format!("{}/{name}", self.base))
            .timeout(Duration::from_secs(seconds))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| {
                tracing::warn!(asset = name, status = ?error.status(), "release download failed");
                INVALID
            })?;
        if response.content_length().is_some_and(|size| size > limit) {
            return Err(INVALID);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| INVALID)? {
            if (bytes.len() + chunk.len()) as u64 > limit {
                return Err(INVALID);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}
