//! A bounded Gemini exchange. Only a complete reply enters the transcript.

use std::sync::Arc;

use runvil_context::{Conversation, InferenceBroker, InferenceRequest, Record, SharedItem};
use runvil_types::{
    ErrorCode, InferenceStopReason, StreamDelta, StreamEventSink, ToolCall, ToolOffer, ToolReply,
};
use serde_json::{Value, json};
use teachpad_session::{BlockId, ChatState, Frame, Session, StudentEvent, Version};

use crate::wording::{self, FAILED};

const MAX_ROUNDS: usize = 4;

pub(super) async fn run(
    broker: &dyn InferenceBroker,
    session: &Session,
    event: &StudentEvent,
) -> Result<(), &'static str> {
    // Snapshot once. The wire view includes scripted dialogue and only the
    // quiz information that the student has already seen.
    let snapshot = session.changes_since(Version::ZERO);
    let (chat, pages) = snapshot.frames().split_last().ok_or(FAILED)?;
    let (request, quiz) = match event {
        StudentEvent::RegeneratePressed { .. } => (wording::REGENERATE.to_owned(), None),
        StudentEvent::QuizAnswered { quiz, .. } => (
            format!("{}\n{}", event.to_model_text(), wording::GRADE),
            Some(*quiz),
        ),
        _ => (event.to_model_text(), None),
    };
    let context = serde_json::to_string(&(pages.last(), chat)).map_err(|_| FAILED)?;
    let page = match event {
        StudentEvent::UserMessage { page, .. } | StudentEvent::RegeneratePressed { page } => {
            page.as_ref()
        }
        _ => None,
    };
    let mut history = Conversation::default();
    history
        .push(Record::exact(SharedItem::system(wording::instructions(page))).map_err(|_| FAILED)?)
        .map_err(|_| FAILED)?;
    history
        .push(Record::user(wording::request(&context, &request, page)))
        .map_err(|_| FAILED)?;
    let model = super::model_id().map_err(|error| provider_failure(&error))?;
    let tools = tools(quiz.is_some());
    for _ in 0..MAX_ROUNDS {
        session.set_state(ChatState::Working);
        let sent = history
            .project()
            .map_err(|error| provider_failure(&error))?;
        let infer_request =
            InferenceRequest::new(model.clone(), sent, tools.clone(), super::model_options())
                .map_err(|error| provider_failure(&error))?;
        let on_event: Option<StreamEventSink> = (quiz.is_none() && broker.supports_streaming())
            .then(|| {
                let progress = session.clone();
                Arc::new(move |event: runvil_types::StreamEvent| {
                    if let Some(StreamDelta::Text(piece)) = event.into_delta() {
                        progress.append_reply(&piece);
                    }
                }) as StreamEventSink
            });
        let reply = broker
            .infer(infer_request, on_event)
            .await
            .map_err(|error| provider_failure(&error))?;
        if !matches!(
            reply.stop_reason(),
            InferenceStopReason::Stop | InferenceStopReason::ToolCalls
        ) {
            return Err(FAILED);
        }
        let calls = reply.pending_calls();
        if calls.is_empty() {
            let text = reply.visible_text();
            if quiz.is_some() || text.trim().is_empty() {
                return Err(FAILED);
            }
            session.assistant_message(&text);
            return Ok(());
        }
        if let (Some(id), [call]) = (quiz, calls.as_slice())
            && call.name() == "grade"
        {
            return mark(session, id, call);
        }
        let results = calls
            .into_iter()
            .map(|call| read_page(call, pages))
            .collect();
        history
            .append_exchange(&reply, results)
            .map_err(|error| provider_failure(&error))?;
    }
    Err(FAILED)
}

fn provider_failure(error: &runvil_types::Error) -> &'static str {
    tracing::warn!(code = ?error.code, "Gemini turn failed");
    match error.code {
        ErrorCode::Unavailable | ErrorCode::ModelRequired | ErrorCode::RequirementsUnmet => {
            wording::SETUP
        }
        ErrorCode::Timeout => wording::TIMEOUT,
        _ => FAILED,
    }
}

fn tools(grading: bool) -> Vec<ToolOffer> {
    let mut tools = vec![ToolOffer {
        name: "read_page".into(),
        description: wording::READ.into(),
        input_schema: json!({
            "type":"object", "properties":{"page":{"type":"integer"}}, "required":["page"]
        }),
    }];
    if grading {
        tools.push(ToolOffer {
            name: "grade".into(),
            description: wording::GRADE.into(),
            input_schema: json!({
                "type":"object", "properties":{
                    "verdict":{"type":"string","enum":["correct","incorrect"]},
                    "feedback":{"type":"string"}
                }, "required":["verdict","feedback"]
            }),
        });
    }
    tools
}

fn read_page(call: &ToolCall, pages: &[Frame]) -> ToolReply {
    let page = call
        .arguments
        .get("page")
        .and_then(Value::as_u64)
        .and_then(|number| usize::try_from(number).ok())
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| pages.get(index));
    if call.name() == "read_page"
        && call.arguments.len() == 1
        && let Some(page) = page
        && let Ok(text) = serde_json::to_string(page)
    {
        return ToolReply::text(call, text);
    }
    ToolReply::error(call, wording::READ)
}

/// Only the host knows which quiz this turn may mark. Session::apply
/// validates the verdict and feedback before committing either.
fn mark(session: &Session, quiz: BlockId, call: &ToolCall) -> Result<(), &'static str> {
    let mut args = call.arguments.clone();
    if args.insert("quiz".into(), json!(quiz)).is_some() {
        return Err(FAILED);
    }
    session
        .apply("quiz_result", &Value::Object(args))
        .map_err(|_| FAILED)?;
    Ok(())
}
