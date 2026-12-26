//! Review notes are stored independently of a tutor turn or an open tab.
//! Both local previews and catalog lessons use the same guarded handlers.

mod notebook;

use std::collections::HashMap;

use axum::extract::{DefaultBodyLimit, FromRequestParts, Path};
use axum::http::{StatusCode, request::Parts};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use teachpad_session::PageContext;

use self::notebook::{Note, Notebook};
use super::Shared;

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/review/notes", get(status).post(record))
        .route("/review/save", post(save))
        .route("/play/{digest}/review/notes", get(status).post(record))
        .route("/play/{digest}/review/save", post(save))
        .layer(DefaultBodyLimit::max(256 * 1024))
}

impl FromRequestParts<Shared> for Notebook {
    type Rejection = StatusCode;

    async fn from_request_parts(
        parts: &mut Parts,
        library: &Shared,
    ) -> Result<Self, Self::Rejection> {
        let folder = library
            .root
            .review_folder
            .as_deref()
            .ok_or(StatusCode::NOT_FOUND)?;
        let Path(params) = Path::<HashMap<String, String>>::from_request_parts(parts, library)
            .await
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        let lesson = match params.get("digest") {
            Some(digest) => library.find(digest).await.and_then(|state| state.lesson),
            None => library.root.lesson.clone(),
        }
        .ok_or(StatusCode::NOT_FOUND)?;
        Ok(Self::new(folder, &lesson))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    id: String,
    page: PageContext,
    text: String,
}

#[derive(Serialize)]
struct Receipt {
    count: usize,
    path: String,
}

#[derive(Serialize)]
struct Document {
    #[serde(flatten)]
    receipt: Receipt,
    formatted: bool,
    markdown: String,
}

async fn status(book: Notebook) -> Result<Json<Receipt>, StatusCode> {
    Ok(Json(book.status().await?))
}

async fn record(
    book: Notebook,
    Json(input): Json<Submission>,
) -> Result<Json<Receipt>, StatusCode> {
    if !(1..=64).contains(&input.id.len())
        || !input
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || input.text.trim().is_empty()
        || input.text.len() > 32_768
    {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let note = Note {
        id: input.id,
        page: input.page.id().to_owned(),
        number: input.page.number(),
        title: input.page.title().to_owned(),
        text: input.text,
    };
    Ok(Json(book.record(note).await?))
}

async fn save(book: Notebook) -> Result<Json<Document>, StatusCode> {
    // Release the file lock during inference. A concurrent note takes priority
    // over any draft that the formatter started before it arrived.
    let snapshot = book.snapshot().await?;
    let draft = teachpad_demo::format_review(snapshot.input()).await.ok();
    Ok(Json(book.finish(snapshot, draft).await?))
}

#[cfg(test)]
mod tests;
