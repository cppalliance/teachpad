//! HTTP work has a deadline. Upgraded sockets live until the peer or server stops.

use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use teachpad_session::Session;
use tokio::sync::{mpsc, watch};

use crate::assets::UiSource;
use crate::error::Refusal;
use crate::{assets, commands, cross_site, csp, socket};

/// What every route can reach.
#[derive(Debug, Clone)]
pub(crate) struct AppState {
    pub(crate) review_folder: Option<std::sync::Arc<std::path::Path>>,
    pub(crate) library_folder: Option<std::sync::Arc<std::path::Path>>,
    pub(crate) home: bool,
    pub(crate) lesson: Option<crate::LessonPack>,
    pub(crate) speech: crate::speech::Service,
    /// The session the sockets read and the command route writes.
    pub(crate) session: Session,
    /// Where the UI files come from.
    pub(crate) ui: UiSource,
    /// Turns `true` when the server begins to stop. Every socket task
    /// watches it.
    pub(crate) stopping: watch::Receiver<bool>,
    /// Held by every socket task for as long as it runs. The server waits
    /// until the last holder is gone.
    pub(crate) open: mpsc::Sender<()>,
}

/// Builds the router. The guard covers sockets and API requests,
/// and the content policy covers every response.
pub(crate) fn router(state: AppState) -> Router {
    let guarded = commands::routes()
        .layer(middleware::from_fn(deadline))
        .merge(socket::routes())
        .merge(crate::speech::routes())
        .layer(middleware::from_fn(cross_site::guard));
    assets::routes()
        .merge(crate::pack::routes())
        .layer(middleware::from_fn(deadline))
        .merge(guarded)
        .with_state(state.clone())
        .merge(crate::library::routes(state))
        .layer(middleware::from_fn(csp::stamp))
}

const HTTP_LIMIT: Duration = Duration::from_secs(30);

async fn deadline(request: Request, next: Next) -> Response {
    let command = request.method() == axum::http::Method::POST;
    match tokio::time::timeout(HTTP_LIMIT, next.run(request)).await {
        Ok(response) => response,
        // The only await in a command is reading the body. Applying it and
        // returning the receipt happen in the same poll.
        Err(_) if command => Refusal::Timeout.into_response(),
        Err(_) => {
            tracing::error!("UI read timed out");
            Refusal::Internal.into_response()
        }
    }
}

/// Helpers for the router tests of this crate.
#[cfg(test)]
pub(crate) mod testing {
    use axum::Router;
    use axum::response::Response;
    use serde_json::Value;
    use teachpad_session::Session;
    use tokio::sync::{mpsc, watch};

    use super::AppState;
    use crate::assets::UiSource;

    /// Makes a session with no host behind it.
    pub(crate) fn session() -> Session {
        Session::new().0
    }

    /// Builds the router over a new session and the built UI files.
    pub(crate) fn router() -> Router {
        router_over(session())
    }

    /// Builds the router over a given session.
    pub(crate) fn router_over(session: Session) -> Router {
        build(session, UiSource::Embedded)
    }

    /// Builds the router with the UI files from a given source.
    pub(crate) fn router_with(ui: UiSource) -> Router {
        build(session(), ui)
    }

    fn build(session: Session, ui: UiSource) -> Router {
        build_with_pack(session, ui, None)
    }

    pub(crate) fn build_with_pack(
        session: Session,
        ui: UiSource,
        lesson: Option<crate::LessonPack>,
    ) -> Router {
        let (_stop, stopping) = watch::channel(false);
        let (open, _closed) = mpsc::channel(1);
        super::router(AppState {
            review_folder: None,
            library_folder: None,
            home: false,
            lesson,
            speech: crate::speech::Service::default(),
            session,
            ui,
            stopping,
            open,
        })
    }

    /// Reads a response body as text.
    pub(crate) async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is read");
        String::from_utf8(bytes.to_vec()).expect("the body is UTF-8")
    }

    /// Reads a response body as JSON. A body that is no JSON reads as
    /// `null`.
    pub(crate) async fn body_json(response: Response) -> Value {
        serde_json::from_str(&body_text(response).await).unwrap_or(Value::Null)
    }
}
