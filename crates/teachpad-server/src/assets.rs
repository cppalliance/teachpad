//! The UI files and the routes that serve them.
//!
//! The files are named in code. A request picks one of them by its route,
//! so a request path never becomes a file path.

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::app::AppState;
use crate::error::Refusal;

/// The UI files under `$OUT_DIR/ui-dist/`, written by this crate's build
/// script. Both debug and release builds embed the same files.
#[derive(rust_embed::Embed)]
#[folder = "$OUT_DIR/ui-dist/"]
struct Embedded;

/// Where the UI files come from.
#[derive(Debug, Clone, Default)]
pub(crate) enum UiSource {
    /// The files built with this crate.
    #[default]
    Embedded,
    /// The files of the same names in a folder on disk, read on every
    /// request, so a rebuilt bundle shows on refresh.
    Folder(Arc<Path>),
}

/// One of the files the UI is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiFile {
    Page,
    Script,
    Microphone,
    Styles,
}

impl UiFile {
    fn name(self) -> &'static str {
        match self {
            Self::Page => "index.html",
            Self::Script => "app.js",
            Self::Microphone => "microphone.js",
            Self::Styles => "app.css",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Page => "text/html; charset=utf-8",
            Self::Script | Self::Microphone => "text/javascript; charset=utf-8",
            Self::Styles => "text/css; charset=utf-8",
        }
    }
}

/// The routes of the UI files: the page at `/`, and its script and styles.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(page))
        .route("/home", get(home))
        .route("/app.js", get(script))
        .route("/microphone.js", get(microphone))
        .route("/app.css", get(styles))
}

async fn home(State(mut state): State<AppState>) -> Response {
    state.home = true;
    page(State(state)).await
}

pub(crate) async fn page(State(state): State<AppState>) -> Response {
    serve(&state, UiFile::Page).await
}

async fn script(State(state): State<AppState>) -> Response {
    serve(&state, UiFile::Script).await
}

async fn microphone(State(state): State<AppState>) -> Response {
    serve(&state, UiFile::Microphone).await
}

async fn styles(State(state): State<AppState>) -> Response {
    serve(&state, UiFile::Styles).await
}

/// Answers with one UI file, or with a refusal when its source lacks it.
async fn serve(state: &AppState, file: UiFile) -> Response {
    let bytes = match &state.ui {
        UiSource::Embedded => Embedded::get(file.name()).map(|found| found.data.into_owned()),
        UiSource::Folder(folder) => match read_file(folder, file).await {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                tracing::error!(file = file.name(), %error, "a UI file could not be read");
                return Refusal::Internal.into_response();
            }
        },
    };
    match bytes {
        Some(bytes) if file == UiFile::Page && (state.home || state.lesson.is_some()) => {
            let head = if state.home {
                "<head><meta name=\"teachpad-home\" content=\"library\">"
            } else {
                "<head><meta name=\"teachpad-lesson\" content=\"./lesson\">"
            };
            let marker = if state.review_folder.is_some() {
                "<meta name=\"teachpad-review\" content=\"enabled\">"
            } else {
                ""
            };
            let html =
                String::from_utf8_lossy(&bytes).replacen("<head>", &format!("{head}{marker}"), 1);
            axum::response::Html(html).into_response()
        }
        Some(bytes) => ([(header::CONTENT_TYPE, file.content_type())], bytes).into_response(),
        None => Refusal::FileMissing(file.name()).into_response(),
    }
}

/// The development folder contains three direct children. Never follow a
/// link to an unrelated file outside the bundle.
async fn read_file(folder: &Path, file: UiFile) -> std::io::Result<Vec<u8>> {
    let path = folder.join(file.name());
    if !tokio::fs::symlink_metadata(&path).await?.is_file() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    tokio::fs::read(path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use crate::app::testing::{body_json, body_text, router, router_with};

    async fn get_from(app: Router, uri: &str) -> Response {
        let request = Request::builder()
            .uri(uri)
            .body(Body::empty())
            .expect("static request parts are valid");
        app.oneshot(request)
            .await
            .expect("the router is infallible")
    }

    fn content_type(response: &Response) -> &str {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn the_built_files_are_served_by_name() {
        let page = get_from(router(), "/").await;
        assert_eq!(page.status(), StatusCode::OK);
        assert_eq!(content_type(&page), "text/html; charset=utf-8");
        let html = body_text(page).await;
        assert!(html.contains("<main class=\"textbook\">"));
        assert!(html.contains("src=\"/app.js\""));
        assert!(html.contains("href=\"/app.css\""));
        // The build puts the icons of both design files into the page.
        assert!(html.contains("id=\"i-info\""));
        assert!(html.contains("id=\"i-send\""));

        let script = get_from(router(), "/app.js").await;
        let worklet = get_from(router(), "/microphone.js").await;
        assert_eq!(worklet.status(), StatusCode::OK);
        assert!(body_text(worklet).await.contains("registerProcessor"));
        assert_eq!(script.status(), StatusCode::OK);
        assert_eq!(content_type(&script), "text/javascript; charset=utf-8");

        let styles = get_from(router(), "/app.css").await;
        assert_eq!(styles.status(), StatusCode::OK);
        assert_eq!(content_type(&styles), "text/css; charset=utf-8");
        assert!(body_text(styles).await.contains("--paper"));
    }

    #[tokio::test]
    async fn no_other_path_reaches_a_file() {
        for uri in [
            "/index.html",
            "/app.js.map",
            "/../Cargo.toml",
            "/src/main.ts",
            "/%2e%2e/Cargo.toml",
            "/app.js%2f..%2fCargo.toml",
        ] {
            let disk = UiSource::Folder(Arc::from(Path::new(".")));
            for app in [router(), router_with(disk)] {
                let response = get_from(app, uri).await;
                assert_eq!(response.status(), StatusCode::NOT_FOUND, "for {uri}");
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_cannot_publish_an_external_file() {
        let folder = tempfile::TempDir::new().expect("a temp folder");
        let private = tempfile::NamedTempFile::new().expect("a private file");
        std::os::unix::fs::symlink(private.path(), folder.path().join("app.js")).expect("link");
        let app = router_with(UiSource::Folder(Arc::from(folder.path())));
        assert_eq!(
            get_from(app, "/app.js").await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn an_io_failure_keeps_the_path_and_os_error_out_of_the_response() {
        // An embedded NUL fails on every OS, even for privileged test users.
        let app = router_with(UiSource::Folder(Arc::from(Path::new("private\0folder"))));
        let response = get_from(app, "/").await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            body_json(response).await,
            serde_json::json!({
                "error": {"code": "internal", "message": "server error"}
            })
        );
    }

    #[tokio::test]
    async fn a_folder_serves_its_own_three_files() {
        let folder = tempfile::TempDir::new().expect("a temp folder");
        std::fs::write(folder.path().join("index.html"), "<p>from the folder</p>")
            .expect("the page is written");
        std::fs::write(folder.path().join("app.css"), ".from-the-folder {}")
            .expect("the styles are written");
        let source = UiSource::Folder(Arc::from(folder.path()));

        let page = get_from(router_with(source.clone()), "/").await;
        assert_eq!(content_type(&page), "text/html; charset=utf-8");
        assert_eq!(body_text(page).await, "<p>from the folder</p>");
        let styles = get_from(router_with(source.clone()), "/app.css").await;
        assert_eq!(body_text(styles).await, ".from-the-folder {}");

        // The folder has no script, and the built one stays out of it.
        let script = get_from(router_with(source), "/app.js").await;
        assert_eq!(script.status(), StatusCode::NOT_FOUND);
        let refusal = body_json(script).await;
        assert_eq!(refusal["error"]["code"], "file_missing");
        assert_eq!(refusal["error"]["message"], "ui file not found: app.js");
    }
}
