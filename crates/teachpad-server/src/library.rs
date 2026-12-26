//! The app reads one public release. Browser input only selects a digest
//! from that catalog, never an arbitrary URL, filesystem path or script.

mod release;
mod review;
mod store;

use std::collections::VecDeque;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use teachpad_demo::{Pace, Script};
use teachpad_session::Session;
use tokio::sync::{Mutex, RwLock};

use self::release::{Catalog, Listing};
use self::store::Store;
use crate::app::AppState;
use crate::{LessonPack, assets, cross_site, pack, socket};

struct Library {
    root: AppState,
    store: Store,
    catalog: RwLock<Option<Catalog>>,
    // Serialize first opens to bound decompression and avoid duplicate tutors.
    preparing: Mutex<()>,
    opened: Mutex<VecDeque<OpenLesson>>,
}

struct OpenLesson {
    digest: String,
    state: AppState,
    tutor: tokio::task::JoinHandle<()>,
}

impl Drop for OpenLesson {
    fn drop(&mut self) {
        self.tutor.abort();
    }
}

impl Library {
    async fn listing(&self, digest: &str) -> Result<Listing, StatusCode> {
        self.catalog
            .read()
            .await
            .as_ref()
            .and_then(|catalog| catalog.lessons.iter().find(|row| row.sha256 == digest))
            .cloned()
            .ok_or(StatusCode::NOT_FOUND)
    }

    async fn find(&self, digest: &str) -> Option<AppState> {
        let mut cache = self.opened.lock().await;
        let index = cache.iter().position(|lesson| lesson.digest == digest)?;
        let lesson = cache.remove(index)?;
        let state = lesson.state.clone();
        cache.push_front(lesson);
        Some(state)
    }

    async fn remember(&self, digest: String, lesson: LessonPack) {
        let script = Script::companion(lesson.title(), lesson.tutor_notes());
        let (session, mut events) = Session::new();
        let state = AppState {
            lesson: Some(lesson),
            home: false,
            session: session.clone(),
            ..self.root.clone()
        };
        let mut cache = self.opened.lock().await;
        let tutor = tokio::spawn(async move {
            if let Err(error) = teachpad_demo::run(&session, &mut events, &script, Pace::Live).await
            {
                tracing::error!(%error, "lesson tutor stopped");
            }
        });
        cache.push_front(OpenLesson {
            digest,
            state,
            tutor,
        });
        // Each validated lesson can hold up to 64 MiB of uncompressed content.
        cache.truncate(3);
    }
}

type Shared = Arc<Library>;

pub(crate) fn routes(root: AppState) -> Router {
    let store = Store::new(root.library_folder.as_deref());
    build(root, store)
}

fn build(root: AppState, store: Store) -> Router {
    let library = Arc::new(Library {
        root,
        store,
        catalog: RwLock::default(),
        preparing: Mutex::new(()),
        opened: Mutex::default(),
    });
    Router::new()
        .route("/api/catalog", get(catalog))
        .route("/api/covers/{digest}", get(cover))
        .route("/api/lessons/{digest}", post(open))
        .route("/play/{digest}/ws", get(upgrade))
        .merge(review::routes())
        .layer(middleware::from_fn(cross_site::guard))
        // The opaque sandbox needs to load its own relative assets.
        .route("/play/{digest}/", get(page))
        .route("/play/{digest}/lesson", get(start))
        .route("/play/{digest}/lesson/web/{*path}", get(asset))
        .with_state(library)
}

async fn catalog(State(library): State<Shared>) -> Result<Response, StatusCode> {
    // This request is the installer smoke test's signal that app.js ran.
    tracing::info!("library requested");
    let _guard = library.preparing.lock().await;
    let catalog = library.store.sync().await?;
    *library.catalog.write().await = Some(catalog.clone());
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(catalog)).into_response())
}

async fn cover(
    State(library): State<Shared>,
    Path(digest): Path<String>,
) -> Result<Response, StatusCode> {
    let listing = library.listing(&digest).await?;
    let bytes = library.store.cover(&listing).await?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                listing.cover_type().ok_or(StatusCode::NOT_FOUND)?,
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

async fn open(
    State(library): State<Shared>,
    Path(digest): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let listing = library.listing(&digest).await?;
    let _guard = library.preparing.lock().await;
    if library.find(&digest).await.is_none() {
        let lesson = library.store.lesson(listing).await?;
        library.remember(digest, lesson).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn page(State(library): State<Shared>, Path(digest): Path<String>) -> Response {
    match library.find(&digest).await {
        Some(state) => assets::page(State(state)).await,
        None => Redirect::temporary("/home").into_response(),
    }
}

async fn upgrade(
    State(library): State<Shared>,
    Path(digest): Path<String>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    let state = library.find(&digest).await.ok_or(StatusCode::NOT_FOUND)?;
    Ok(socket::upgrade(State(state), ws).await)
}

async fn start(
    State(library): State<Shared>,
    Path(digest): Path<String>,
) -> Result<Redirect, StatusCode> {
    let lesson = library
        .find(&digest)
        .await
        .and_then(|state| state.lesson)
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Redirect::temporary(&format!(
        "/play/{digest}/lesson/{}",
        lesson.entry()
    )))
}

async fn asset(
    State(library): State<Shared>,
    Path((digest, path)): Path<(String, String)>,
) -> Result<Response, StatusCode> {
    let state = library.find(&digest).await.ok_or(StatusCode::NOT_FOUND)?;
    pack::asset(State(state), Path(path)).await
}

#[cfg(test)]
mod tests;
