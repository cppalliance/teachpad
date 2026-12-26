//! A lesson is opened once. HTTP lookups only see the validated web assets.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek};
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as RoutePath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use serde::Deserialize;

use crate::app::AppState;

pub(crate) const BUDGET: u64 = 64 * 1024 * 1024;
const POLICY: &str = "sandbox allow-scripts allow-downloads; default-src 'none'; \
    script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; \
    media-src 'self'; frame-ancestors 'self'; base-uri 'none'; form-action 'none'";

/// A validated version-one ZIP lesson shared by the server and the tutor.
///
/// ```no_run
/// use teachpad_server::LessonPack;
/// let lesson = LessonPack::open("preview.teachpad")?;
/// println!("{}",lesson.title());
/// # Ok::<(),std::io::Error>(())
/// ```
#[derive(Clone, Debug)]
pub struct LessonPack(Arc<Contents>);

#[derive(Debug)]
struct Contents {
    id: Option<String>,
    title: String,
    entry: String,
    notes: String,
    files: BTreeMap<String, Bytes>,
}

#[derive(Deserialize)]
struct Manifest {
    id: Option<String>,
    format: u32,
    title: String,
    entry: String,
    plan: String,
}

#[derive(Deserialize)]
struct Plan {
    milestones: Vec<Milestone>,
}

#[derive(Deserialize)]
struct Milestone {
    title: String,
    objective: String,
    tutor: Option<String>,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

impl LessonPack {
    /// Read a self-contained website without extracting files onto disk.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the archive cannot be read or its layout,
    /// entry page, learning map or size is invalid. No session changes.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = File::open(path)?;
        if file.metadata()?.len() > BUDGET {
            return Err(invalid("lesson archive exceeds 64 MiB"));
        }
        Self::read(BufReader::new(file))
    }

    /// The title to display beside the tutor.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.0.title
    }

    /// The objectives and teaching notes for the tutor's lesson context.
    #[must_use]
    pub fn tutor_notes(&self) -> &str {
        &self.0.notes
    }

    pub(crate) fn id(&self) -> Option<&str> {
        self.0.id.as_deref()
    }

    pub(crate) fn entry(&self) -> &str {
        &self.0.entry
    }

    pub(crate) fn read(reader: impl Read + Seek) -> io::Result<Self> {
        let mut files = read_files(reader)?;
        let manifest: Manifest = serde_json::from_str(text(&files, "manifest.json")?)?;
        if manifest.format != 1
            || manifest.title.trim().is_empty()
            || !manifest.entry.starts_with("web/")
            || !Path::new(&manifest.entry)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
            || !files.contains_key(&manifest.entry)
        {
            return Err(invalid(
                "expected format 1, a title and an HTML entry under web/",
            ));
        }
        let plan: Plan = serde_json::from_str(text(&files, &manifest.plan)?)?;
        let mut seen = BTreeSet::new();
        let mut notes = String::new();
        for stop in plan.milestones {
            notes.push_str(&stop.title);
            notes.push_str(" — ");
            notes.push_str(&stop.objective);
            notes.push('\n');
            if let Some(path) = stop.tutor
                && seen.insert(path.clone())
            {
                notes.push_str(text(&files, &path)?);
                notes.push('\n');
            }
            if notes.len() > 32_768 {
                return Err(invalid("lesson context exceeds 32 KiB"));
            }
        }
        if notes.is_empty() {
            return Err(invalid("missing lesson milestones"));
        }
        files.retain(|name, _| name.starts_with("web/"));
        Ok(Self(Arc::new(Contents {
            id: manifest.id,
            title: manifest.title,
            entry: manifest.entry,
            notes,
            files,
        })))
    }
}

fn text<'a>(files: &'a BTreeMap<String, Bytes>, name: &str) -> io::Result<&'a str> {
    files
        .get(name)
        .filter(|data| data.len() <= 65_536)
        .and_then(|data| std::str::from_utf8(data).ok())
        .ok_or_else(|| {
            invalid(&format!(
                "missing or invalid UTF-8 lesson file (64 KiB maximum): {name}"
            ))
        })
}

fn read_files(reader: impl Read + Seek) -> io::Result<BTreeMap<String, Bytes>> {
    let mut zip = zip::ZipArchive::new(reader)?;
    if zip.len() > 1024 || zip.has_overlapping_files()? {
        return Err(invalid("too many or overlapping lesson files"));
    }
    let mut files = BTreeMap::new();
    let mut left = BUDGET;
    for i in 0..zip.len() {
        let file = zip.by_index(i)?;
        let name = file.name()?.into_owned();
        if file.is_symlink()
            || name.trim_end_matches('/').split('/').any(|part| {
                matches!(part, "" | "." | "..")
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            })
        {
            return Err(invalid("invalid lesson path or link"));
        }
        if file.is_dir() {
            continue;
        }
        let size = file.size();
        left = left
            .checked_sub(size)
            .ok_or_else(|| invalid("expanded lesson exceeds 64 MiB"))?;
        let mut data = Vec::new();
        let actual = file.take(size + 1).read_to_end(&mut data)?;
        if actual as u64 != size || files.insert(name, Bytes::from(data)).is_some() {
            return Err(invalid("duplicate or truncated lesson file"));
        }
    }
    Ok(files)
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/lesson", get(start))
        .route("/lesson/web/{*path}", get(asset))
}

async fn start(State(state): State<AppState>) -> Result<Redirect, StatusCode> {
    let lesson = state.lesson.ok_or(StatusCode::NOT_FOUND)?;
    Ok(Redirect::temporary(&format!("/lesson/{}", lesson.0.entry)))
}

pub(crate) async fn asset(
    State(state): State<AppState>,
    RoutePath(path): RoutePath<String>,
) -> Result<Response, StatusCode> {
    let lesson = state.lesson.ok_or(StatusCode::NOT_FOUND)?;
    let data = lesson
        .0
        .files
        .get(&format!("web/{path}"))
        .ok_or(StatusCode::NOT_FOUND)?;
    let mime = match path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_SECURITY_POLICY, POLICY),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        data.clone(),
    )
        .into_response())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::testing::{body_text, build_with_pack, session};
    use crate::assets::UiSource;
    use axum::body::Body;
    use axum::http::Request;
    use std::io::{Cursor, Write};
    use tower::ServiceExt;
    use zip::write::SimpleFileOptions;

    pub(crate) fn archive(entry: &str, extra: &str) -> Cursor<Vec<u8>> {
        named_archive("example", entry, extra)
    }

    pub(crate) fn named_archive(id: &str, entry: &str, extra: &str) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let manifest =
            serde_json::json!({"format":1,"id":id,"title":"Preview","entry":entry,"plan":"plan.json"})
                .to_string();
        for (name, content) in [
            ("manifest.json", manifest.as_str()),
            (
                "plan.json",
                r#"{"milestones":[{"title":"First section","objective":"Explain the example","tutor":"tutor/guide.md"}]}"#,
            ),
            ("web/index.html", "<img src=\"image.png\">"),
            ("tutor/guide.md", "Let the student guess first."),
            (extra, "image data"),
        ] {
            zip.start_file(name, SimpleFileOptions::default())
                .expect("start ZIP entry");
            zip.write_all(content.as_bytes()).expect("write ZIP entry");
        }
        zip.finish().expect("finish test pack")
    }

    #[test]
    fn rejects_missing_non_web_and_unsafe_paths() {
        for (entry, path) in [
            ("web/missing.html", "web/image.png"),
            ("tutor/guide.md", "web/image.png"),
            ("web/index.html", "web/../outside"),
        ] {
            assert!(LessonPack::read(archive(entry, path)).is_err());
        }
    }

    #[tokio::test]
    async fn serves_only_sandboxed_web_assets_and_gives_the_tutor_its_guide() {
        let lesson =
            LessonPack::read(archive("web/index.html", "web/image.png")).expect("valid lesson");
        assert_eq!(lesson.title(), "Preview");
        assert!(
            lesson
                .tutor_notes()
                .contains("Let the student guess first.")
        );
        let app = build_with_pack(session(), UiSource::Embedded, Some(lesson));
        let get = |url: &str| {
            app.clone()
                .oneshot(Request::get(url).body(Body::empty()).expect("request"))
        };
        assert!(
            body_text(get("/").await.expect("shell"))
                .await
                .contains("teachpad-lesson")
        );
        let start = get("/lesson").await.expect("open");
        assert_eq!(start.headers()[header::LOCATION], "/lesson/web/index.html");
        let html = get("/lesson/web/index.html").await.expect("entry");
        assert_eq!(html.headers()[header::CONTENT_SECURITY_POLICY], POLICY);
        assert!(!POLICY.contains("allow-same-origin"));
        assert!(body_text(html).await.contains("image.png"));
        let photo = get("/lesson/web/image.png").await.expect("photo");
        assert_eq!(photo.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(body_text(photo).await, "image data");
        for uri in [
            "/lesson/tutor/guide.md",
            "/lesson/manifest.json",
            "/lesson/web/missing.png",
        ] {
            assert_eq!(
                get(uri).await.expect("response").status(),
                StatusCode::NOT_FOUND
            );
        }
    }
}
