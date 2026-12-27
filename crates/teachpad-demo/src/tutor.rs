//! One tutor per live session. Script playback and the browser never see a key.

mod review;
mod turn;

pub use review::{ReviewError, format_review};

use std::collections::BTreeMap;
use std::time::Duration;

use runvil_host::client::Model;
use runvil_host::keys::KeyStore;
use teachpad_session::{ChatState, QuizAnswer, Session, StudentEvent};

use crate::wording;

const MODEL: &str = "gemini/gemini-4-hydrogen";
const TURN_LIMIT: Duration = Duration::from_secs(90);

async fn resolve_model() -> Result<Model, &'static str> {
    // The platform keyring can block on an OS credential prompt.
    tokio::task::spawn_blocking(|| {
        let endpoints = KeyStore::open_default().endpoints()?;
        Model::resolve(&endpoints, MODEL)
    })
    .await
    .map_err(|_| wording::SETUP)?
    .map_err(|error| {
        tracing::warn!(code = ?error.code, "cannot configure Gemini");
        wording::SETUP
    })
}

fn model_options() -> runvil_types::InferenceOptions {
    runvil_types::InferenceOptions::default().with_effort("low")
}

#[derive(Default)]
pub(crate) struct Tutor {
    model: Option<Model>,
    pending: BTreeMap<String, StudentEvent>,
}

impl Tutor {
    pub(crate) async fn answer(&mut self, session: &Session, event: StudentEvent) {
        let event = match event {
            StudentEvent::ContinuePressed { .. } => {
                session.notice(wording::END);
                return;
            }
            // The lesson has already marked these and displayed feedback.
            StudentEvent::QuizAnswered {
                answer: QuizAnswer::Picks { .. },
                ..
            } => return,
            StudentEvent::UserMessage { ref text, .. } => text
                .strip_prefix("retry ")
                .and_then(|id| self.pending.remove(id))
                .unwrap_or(event),
            other => other,
        };

        session.set_state(ChatState::Working);
        let mut working = Working(session, ChatState::AwaitingInput);
        let result = tokio::time::timeout(TURN_LIMIT, self.respond(session, &event)).await;
        let problem = match result {
            Ok(Ok(())) => return,
            Ok(Err(message)) => message,
            Err(_) => wording::TIMEOUT,
        };
        // Resolve the endpoint again after a failure so a repaired key works.
        self.model = None;
        working.1 = ChatState::Unavailable;
        session.notice(problem);
        if let StudentEvent::QuizAnswered { quiz, .. } = &event {
            let id = quiz.to_string();
            session.notice(&wording::retry(&id));
            self.pending.insert(id, event);
        }
    }

    async fn respond(
        &mut self,
        session: &Session,
        event: &StudentEvent,
    ) -> Result<(), &'static str> {
        let model = if let Some(model) = &self.model {
            model
        } else {
            let model = resolve_model().await?;
            self.model.insert(model)
        };
        turn::run(model, session, event).await
    }
}

// Dropping a live lesson during inference must also release the composer.
struct Working<'a>(&'a Session, ChatState);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        self.0.set_state(self.1);
    }
}

#[cfg(test)]
mod tests {
    //! Drive the real Runvil client against an isolated Gemini-compatible endpoint.
    use super::*;
    use axum::{Json, Router, routing::post};
    use serde_json::{Value, json};
    use teachpad_session::{StudentEvents, Version};
    use tokio::sync::mpsc;

    async fn fixture(replies: Vec<Value>) -> (Tutor, mpsc::Receiver<Value>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}/v1beta", listener.local_addr().expect("address"));
        let (sent, requests) = mpsc::channel(8);
        let replies = std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter()));
        let route = post(move |Json(body): Json<Value>| {
            let sent = sent.clone();
            let part = replies.lock().expect("lock").next().expect("expected call");
            async move {
                sent.send(body).await.expect("capture request");
                let chunk = json!({"candidates":[{"content":{"role":"model","parts":[part]},"finishReason":"STOP"}]});
                (
                    [("content-type", "text/event-stream")],
                    format!("data: {chunk}\n\n"),
                )
            }
        });
        let app = Router::new().route(
            "/v1beta/models/gemini-4-hydrogen:streamGenerateContent",
            route,
        );
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let endpoints = KeyStore::in_memory()
            .resolver()
            .environment_only()
            .with_environment(|key| match key {
                "GEMINI_BASE_URL" => Some(base.clone()),
                "GEMINI_API_KEY" => Some("test-key".into()),
                _ => None,
            })
            .endpoints()
            .expect("local endpoint");
        let model = Model::resolve(&endpoints, MODEL).expect("Hydrogen");
        (
            Tutor {
                model: Some(model),
                ..Tutor::default()
            },
            requests,
        )
    }

    fn frames(session: &Session) -> Vec<Value> {
        session
            .changes_since(Version::ZERO)
            .frames()
            .iter()
            .map(|frame| serde_json::to_value(frame).expect("frame"))
            .collect()
    }

    async fn answer(tutor: &mut Tutor, session: &Session, events: &mut StudentEvents) {
        let event = events.recv().await.expect("student action");
        tutor.answer(session, event).await;
    }

    #[tokio::test]
    async fn reads_an_earlier_page_and_remembers_the_exchange_on_regenerate() {
        let (mut tutor, mut calls) = fixture(vec![
            json!({"functionCall":{"name":"read_page","args":{"page":1}},"thoughtSignature":"c2lnXzE="}),
            json!({"text":"First explanation."}),
            json!({"text":"Another approach."}),
        ]).await;
        let (session, mut events) = Session::new();
        session
            .apply("new_page", &json!({"section_title":"Earlier topic"}))
            .expect("page");
        session
            .apply("new_page", &json!({"section_title":"Today"}))
            .expect("page");
        session.say("What was on page one?").await.expect("say");
        answer(&mut tutor, &session, &mut events).await;
        let chat = &frames(&session)[2];
        assert_eq!(chat["entries"][1]["text"], "First explanation.", "{chat}");
        assert_eq!(chat["state"], "awaiting_input");
        let first = calls.try_recv().expect("first request");
        assert_eq!(
            first["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "LOW"
        );
        assert!(first.to_string().contains("Today"));
        assert!(!first.to_string().contains("Earlier topic"));
        let second = calls.try_recv().expect("tool follow-up").to_string();
        assert!(second.contains("Earlier topic"));
        assert!(second.contains("c2lnXzE="));
        session.regenerate().await.expect("regenerate");
        answer(&mut tutor, &session, &mut events).await;
        assert!(
            calls
                .try_recv()
                .expect("regeneration")
                .to_string()
                .contains("First explanation.")
        );
        assert_eq!(
            frames(&session)[2]["entries"][2]["text"],
            "Another approach."
        );
    }

    #[tokio::test]
    async fn each_queued_message_carries_its_own_page_without_adding_it_to_chat() {
        let (mut tutor, mut calls) = fixture(vec![
            json!({"text":"First."}),
            json!({"text":"Second."}),
            json!({"text":"Third."}),
            json!({"text":"Fourth."}),
        ])
        .await;
        let (session, mut events) = Session::new();
        session.assistant_message("Introduction.");
        session.set_state(ChatState::Working);
        for (id, kind) in [("one", "say"), ("two", "say"), ("three", "regenerate")] {
            let mut frame = json!({
                "type":kind, "page": {
                    "id":id,"number":2,"title":format!("Title-{id}"),
                    "system":format!("Advice-{id}"), "user":format!("Framing-{id}")
                }
            });
            if kind == "say" {
                frame["text"] = json!(format!("Question-{id}"));
            }
            session
                .submit(serde_json::from_value(frame).expect("student frame"))
                .await
                .expect("queue");
        }
        session.say("Plain request").await.expect("plain message");
        for id in ["one", "two", "three"] {
            answer(&mut tutor, &session, &mut events).await;
            let call = calls.try_recv().expect("request");
            let system = call["systemInstruction"].to_string();
            let user = call["contents"][0]["parts"][0]["text"]
                .as_str()
                .expect("user input");
            assert!(system.contains(&format!("Advice-{id}")), "{call}");
            assert!(!system.contains("Framing-"));
            assert!(!user.contains("Advice-"));
            assert!(user.contains(&format!("Title-{id}")));
            assert!(user.contains(&format!("Framing-{id}")));
            if id == "three" {
                assert!(user.ends_with(wording::REGENERATE));
            } else {
                assert!(user.ends_with(&format!("Question-{id}")));
            }
        }
        answer(&mut tutor, &session, &mut events).await;
        for text in [
            calls.try_recv().expect("plain request").to_string(),
            json!(frames(&session)).to_string(),
        ] {
            assert!(
                !text.contains("Advice-") && !text.contains("Framing-") && !text.contains("Title-")
            );
        }
    }

    #[tokio::test]
    async fn reviews_use_a_separate_low_effort_request_without_tools() {
        let notes =
            json!([{"heading":"## Page 2 · Practice","notes":["Check the wording."]}]).to_string();
        let markdown = "## Page 2 · Practice\n\n- Check the wording.";
        let (tutor, mut calls) = fixture(vec![json!({"text":markdown}), json!({"text":" "})]).await;
        let model = tutor.model.as_ref().expect("configured fixture");
        assert_eq!(
            review::request(model, &notes).await.expect("review"),
            markdown
        );
        let call = calls.try_recv().expect("formatter request");
        assert_eq!(
            call["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "LOW"
        );
        assert!(call.get("tools").is_none(), "{call}");
        assert_eq!(call["contents"][0]["parts"][0]["text"], notes);
        assert!(
            call["systemInstruction"]
                .to_string()
                .contains("Copy each heading exactly once")
        );
        assert!(review::request(model, &notes).await.is_err());
        assert!(format_review("[]").await.is_err());
        assert!(format_review("invalid").await.is_err());
    }

    #[tokio::test]
    async fn a_failed_grade_can_be_retried_without_a_second_submission() {
        let (mut tutor, _calls) = fixture(vec![
            json!({"functionCall":{"name":"grade","args":{"quiz":"b2","verdict":"correct","feedback":"wrong target"}}}),
            json!({"functionCall":{"name":"grade","args":{"verdict":"correct","feedback":"Exactly four."}}}),
        ]).await;
        let (session, mut events) = Session::new();
        session.apply("new_page", &json!({})).expect("page");
        session
            .apply("short_answer", &json!({"question":"Two plus two?"}))
            .expect("quiz");
        session
            .answer_text(serde_json::from_value(json!("b1")).expect("id"), "4")
            .await
            .expect("answer");
        let model = tutor.model.clone();
        answer(&mut tutor, &session, &mut events).await;
        assert_eq!(
            frames(&session)[0]["page"]["blocks"][0]["status"],
            "submitted"
        );
        assert_eq!(frames(&session)[1]["state"], "unavailable");
        tutor.model = model;
        session.say("retry b1").await.expect("retry");
        answer(&mut tutor, &session, &mut events).await;
        let quiz = &frames(&session)[0]["page"]["blocks"][0];
        assert_eq!(quiz["status"], "right", "{quiz}");
        assert_eq!(quiz["feedback"], "Exactly four.");
        assert_eq!(quiz["attempts"], 1);
    }

    #[tokio::test]
    async fn dropping_an_unfinished_turn_releases_the_composer() {
        let (mut tutor, _calls) = fixture(vec![json!({"text":"Too late."})]).await;
        let (session, mut events) = Session::new();
        session.say("Help me.").await.expect("say");
        tokio::select! {
            biased;
            () = answer(&mut tutor, &session, &mut events) => panic!("completed before network I/O"),
            () = std::future::ready(()) => {}
        }
        let chat = &frames(&session)[0];
        assert_eq!(chat["state"], "awaiting_input");
        assert_eq!(chat["entries"].as_array().expect("chat").len(), 1);
    }
}
