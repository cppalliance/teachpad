//! A single tool-free request independent of the tutor and its chat history.

use runvil_context::{InferenceBroker, InferenceRequest, SharedItem};
use runvil_types::{ErrorCode, InferenceStopReason};
use serde::Deserialize;

use super::{ConnectError, TURN_LIMIT, connect_default_broker, model_id, model_options};
use crate::wording;

/// Formatting failed before a complete review could be returned.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct ReviewError(Box<ReviewProblem>);

impl From<ReviewProblem> for ReviewError {
    fn from(problem: ReviewProblem) -> Self {
        Self(Box::new(problem))
    }
}

#[derive(Debug, thiserror::Error)]
enum ReviewProblem {
    #[error("{0}")]
    InvalidNotes(&'static str),
    #[error("{0}")]
    Timeout(&'static str),
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error("{0}")]
    Failed(&'static str),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewPage {
    heading: String,
    notes: Vec<String>,
}

/// Formats a JSON array of page headings and notes through the Runvil daemon.
///
/// This makes a separate request without tutor history or tools, connecting to
/// the local `runvil serve` daemon (or `RUNVIL_GATEWAY_URL` when set). The
/// caller keeps the original notes and checks the headings before saving the
/// result. Retrying makes another inference request.
///
/// # Errors
///
/// Returns a [`ReviewError`] for malformed notes, an unreachable or unlaunchable
/// Runvil daemon, a timeout, a failed inference request, or an incomplete or
/// empty reply.
///
/// # Examples
///
/// ```no_run
/// # async fn example() -> Result<(), teachpad_demo::ReviewError> {
/// let notes = r###"[{"heading":"## Page 2 · Practice","notes":["Check the wording."]}]"###;
/// let markdown = teachpad_demo::format_review(notes).await?;
/// # Ok(())
/// # }
/// ```
pub async fn format_review(notes: &str) -> Result<String, ReviewError> {
    validate_notes(notes)?;
    tokio::time::timeout(TURN_LIMIT, async {
        let broker = connect_default_broker()
            .await
            .map_err(ReviewProblem::from)?;
        request(&broker, notes).await
    })
    .await
    .map_err(|_| ReviewError::from(ReviewProblem::Timeout(wording::TIMEOUT)))?
}

/// Formats a JSON array of page headings and notes using the supplied
/// [`InferenceBroker`].
///
/// This applies the same validation and timeout as [`format_review`] without
/// performing daemon discovery, which allows callers and tests to supply a
/// pre-configured [`runvil_host::client::GatewayBroker`] or mock broker.
///
/// # Errors
///
/// Returns a [`ReviewError`] for malformed notes, a timeout, a failed inference
/// request, or an incomplete or empty reply.
///
/// # Examples
///
/// ```no_run
/// # async fn example(
/// #     broker: &dyn runvil_context::InferenceBroker,
/// # ) -> Result<(), teachpad_demo::ReviewError> {
/// let notes = r###"[{"heading":"## Page 2 · Practice","notes":["Check the wording."]}]"###;
/// let markdown = teachpad_demo::format_review_with_broker(broker, notes).await?;
/// # Ok(())
/// # }
/// ```
pub async fn format_review_with_broker(
    broker: &dyn InferenceBroker,
    notes: &str,
) -> Result<String, ReviewError> {
    validate_notes(notes)?;
    tokio::time::timeout(TURN_LIMIT, request(broker, notes))
        .await
        .map_err(|_| ReviewError::from(ReviewProblem::Timeout(wording::TIMEOUT)))?
}

fn validate_notes(notes: &str) -> Result<(), ReviewError> {
    let pages: Vec<ReviewPage> = serde_json::from_str(notes)
        .map_err(|_| ReviewError::from(ReviewProblem::InvalidNotes(wording::INVALID_REVIEW)))?;
    if pages.is_empty()
        || pages.iter().any(|page| {
            !page.heading.starts_with("## ")
                || page.heading.contains(['\r', '\n'])
                || page.notes.is_empty()
        })
    {
        return Err(ReviewError::from(ReviewProblem::InvalidNotes(
            wording::INVALID_REVIEW,
        )));
    }
    Ok(())
}

pub(super) async fn request(
    broker: &dyn InferenceBroker,
    notes: &str,
) -> Result<String, ReviewError> {
    let model = model_id().map_err(|error| {
        tracing::warn!(code = ?error.code, "invalid review model id");
        ReviewError::from(ReviewProblem::Failed(wording::REVIEW_FAILED))
    })?;
    let messages = vec![SharedItem::system(wording::REVIEW), SharedItem::user(notes)];
    let infer_request = InferenceRequest::new(model, messages, Vec::new(), model_options())
        .map_err(|error| {
            tracing::warn!(code = ?error.code, "invalid review inference request");
            ReviewError::from(ReviewProblem::Failed(wording::REVIEW_FAILED))
        })?;
    let reply = broker.infer(infer_request, None).await.map_err(|error| {
        tracing::warn!(code = ?error.code, "Gemini review formatting failed");
        let message = match error.code {
            ErrorCode::Unavailable | ErrorCode::ModelRequired | ErrorCode::RequirementsUnmet => {
                wording::SETUP
            }
            ErrorCode::Timeout => wording::TIMEOUT,
            _ => wording::REVIEW_FAILED,
        };
        ReviewError::from(ReviewProblem::Failed(message))
    })?;
    let text = reply.visible_text();
    if !matches!(reply.stop_reason(), InferenceStopReason::Stop)
        || !reply.pending_calls().is_empty()
        || text.trim().is_empty()
    {
        return Err(ReviewError::from(ReviewProblem::Failed(
            wording::REVIEW_FAILED,
        )));
    }
    Ok(text)
}
