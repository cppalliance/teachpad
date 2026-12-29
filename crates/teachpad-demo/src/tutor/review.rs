//! A single tool-free request independent of the tutor and its chat history.

use runvil_context::SharedItem;
use runvil_host::client::Model;
use runvil_types::InferenceStopReason;
use serde::Deserialize;

use super::{TURN_LIMIT, model_options, resolve_model};
use crate::wording;

/// Formatting failed before a complete review could be returned.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ReviewError(&'static str);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewPage {
    heading: String,
    notes: Vec<String>,
}

/// Format a JSON array of page headings and notes with the configured Gemini model.
///
/// This makes a separate request without tutor history or tools. The caller
/// keeps the original notes and checks the headings before saving the result.
/// Retrying makes another provider request.
///
/// # Errors
///
/// Returns an error for malformed notes, missing credentials, a timeout, a
/// failed request or an incomplete or empty reply.
///
/// ```no_run
/// # async fn example() -> Result<(), teachpad_demo::ReviewError> {
/// let notes = r###"[{"heading":"## Page 2 · Practice","notes":["Check the wording."]}]"###;
/// let markdown = teachpad_demo::format_review(notes).await?;
/// # Ok(())
/// # }
/// ```
pub async fn format_review(notes: &str) -> Result<String, ReviewError> {
    let pages: Vec<ReviewPage> =
        serde_json::from_str(notes).map_err(|_| ReviewError(wording::INVALID_REVIEW))?;
    if pages.is_empty()
        || pages.iter().any(|page| {
            !page.heading.starts_with("## ")
                || page.heading.contains(['\r', '\n'])
                || page.notes.is_empty()
        })
    {
        return Err(ReviewError(wording::INVALID_REVIEW));
    }
    tokio::time::timeout(TURN_LIMIT, async {
        let model = resolve_model().await.map_err(ReviewError)?;
        request(&model, notes).await
    })
    .await
    .map_err(|_| ReviewError(wording::TIMEOUT))?
}

pub(super) async fn request(model: &Model, notes: &str) -> Result<String, ReviewError> {
    let messages = [SharedItem::system(wording::REVIEW), SharedItem::user(notes)];
    let reply = model
        .infer(&messages)
        .options(model_options())
        .await
        .map_err(|error| {
            tracing::warn!(code=?error.code,"Gemini review formatting failed");
            ReviewError(wording::REVIEW_FAILED)
        })?;
    let text = reply.visible_text();
    if !matches!(reply.stop_reason(), InferenceStopReason::Stop)
        || !reply.pending_calls().is_empty()
        || text.trim().is_empty()
    {
        return Err(ReviewError(wording::REVIEW_FAILED));
    }
    Ok(text)
}
