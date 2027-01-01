//! Session frames produced through the public player and gateway APIs.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use runvil_host::client::{GatewayBroker, GatewayConfig};
use runvil_types::SecretString;
use serde_json::json;
use teachpad_demo::{Pace, Script, format_review_with_broker, play, run_with_broker};
use teachpad_session::{Session, Version};

#[cfg(test)]
mod mock_gateway {
    use std::net::SocketAddr;
    use std::num::NonZeroU32;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::{HeaderMap, StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use runvil_context::InferenceResponse;
    use runvil_host::client::{
        GatewayErrorResponse, InferWireEvent, InferWireRequest, ModelsListResponse, ROUTE_INFER,
        ROUTE_MODELS, encode_sse_event,
    };
    use runvil_types::{
        ErrorCode, ModelCatalog, ModelDescriptor, ModelId, StreamBlockPosition, StreamDelta,
        StreamEvent, ThinkingSupport,
    };

    fn unauthorized_response() -> Response {
        (
            StatusCode::UNAUTHORIZED,
            Json(GatewayErrorResponse::new(runvil_types::Error::specific(
                ErrorCode::Rejected,
                "unauthorized",
            ))),
        )
            .into_response()
    }

    fn has_bearer(headers: &HeaderMap, token: &str) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            == Some(format!("Bearer {token}").as_str())
    }

    pub(super) async fn spawn(
        token: &'static str,
    ) -> (SocketAddr, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let models_hits = Arc::new(AtomicUsize::new(0));
        let infer_hits = Arc::new(AtomicUsize::new(0));

        let models_counter = Arc::clone(&models_hits);
        let infer_counter = Arc::clone(&infer_hits);

        let app = Router::new()
            .route(
                ROUTE_MODELS,
                get(move |headers: HeaderMap| {
                    let models_counter = Arc::clone(&models_counter);
                    async move {
                        models_counter.fetch_add(1, Ordering::SeqCst);
                        if !has_bearer(&headers, token) {
                            return unauthorized_response();
                        }
                        let model = ModelDescriptor::new(
                            ModelId::new("gemini", "gemini-4-hydrogen").expect("model id"),
                            "Gemini 4 Hydrogen",
                            NonZeroU32::new(65_536),
                            ThinkingSupport::Switchable,
                        )
                        .with_provider("gemini")
                        .with_effort_levels(vec!["low".into(), "high".into()])
                        .with_default_effort("low");
                        let catalog = ModelCatalog::new([model]).expect("catalog");
                        (
                            StatusCode::OK,
                            Json(ModelsListResponse::from_catalog(&catalog)),
                        )
                            .into_response()
                    }
                }),
            )
            .route(
                ROUTE_INFER,
                post(
                    move |headers: HeaderMap, Json(wire): Json<InferWireRequest>| {
                        let infer_counter = Arc::clone(&infer_counter);
                        async move {
                            infer_counter.fetch_add(1, Ordering::SeqCst);
                            if !has_bearer(&headers, token) {
                                return unauthorized_response();
                            }
                            if wire.stream {
                                let text = "Start by checking the base case.";
                                let preview = InferWireEvent::Event(StreamEvent::BlockDelta {
                                    at: StreamBlockPosition {
                                        message: 0,
                                        block: 0,
                                    },
                                    piece: StreamDelta::Text(text.into()),
                                });
                                let done = InferWireEvent::Response(Box::new(
                                    InferenceResponse::text("gemini-4-hydrogen", text)
                                        .expect("text reply"),
                                ));
                                let body = format!(
                                    "{}{}",
                                    encode_sse_event(&preview).expect("encode preview"),
                                    encode_sse_event(&done).expect("encode done")
                                );
                                ([(header::CONTENT_TYPE, "text/event-stream")], body)
                                    .into_response()
                            } else {
                                let response = InferenceResponse::text(
                                    "gemini-4-hydrogen",
                                    "## Page 1 · Intro\n\n- Check the base case.",
                                )
                                .expect("review reply");
                                (StatusCode::OK, Json(response)).into_response()
                            }
                        }
                    },
                ),
            );

        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        (addr, models_hits, infer_hits)
    }
}

#[tokio::test]
async fn a_companion_uses_only_the_supplied_title_and_notes_for_its_page() {
    let (session, mut events) = Session::new();
    let script = Script::companion("Current section", "Ask for a second example.");
    play(&session, &mut events, &script, Pace::Instant)
        .await
        .expect("the companion opens");

    let changes = session.changes_since(Version::ZERO);
    let frames = serde_json::to_value(changes.frames()).expect("frames serialize");
    let page = &frames[0]["page"];
    assert_eq!(page["section_title"], "Current section");
    assert_eq!(
        page["blocks"],
        json!([{ "id": "b1", "kind": "exposition", "markdown": "Ask for a second example." }])
    );
    assert_eq!(frames[1]["entries"][0]["kind"], "assistant");
}

#[tokio::test]
async fn a_script_can_retry_one_choice_and_leave_another_response_for_review() {
    let script = Script::parse(
        r#"[
            { "tool": "new_page" },
            { "tool": "pop_quiz", "as": "choice", "args": {
                "question": "Which one?", "options": [
                    { "text": "First", "correct": true },
                    { "text": "Second", "correct": false }
                ]
            } },
            { "answer": { "quiz": "@choice", "picks": [1] } },
            { "answer": { "quiz": "@choice", "picks": [0] } },
            { "tool": "short_answer", "as": "reason", "args": { "question": "Why?" } },
            { "answer": { "quiz": "@reason", "text": "My answer." } },
            { "assistant": "Thanks." },
            { "suggestions": ["Review"] }
        ]"#,
    )
    .expect("the script parses");
    let (session, mut events) = Session::new();
    play(&session, &mut events, &script, Pace::Instant)
        .await
        .expect("every step applies");

    let changes = session.changes_since(Version::ZERO);
    let frames = serde_json::to_value(changes.frames()).expect("frames serialize");
    let blocks = &frames[0]["page"]["blocks"];
    assert_eq!(blocks[0]["status"], "solved");
    assert_eq!(blocks[0]["options"][0]["state"], "right");
    assert_eq!(blocks[0]["options"][1]["state"], "disabled");
    assert_eq!(blocks[1]["status"], "submitted");
    assert_eq!(blocks[1]["answer"], "My answer.");
    assert_eq!(frames[1]["suggestions"], json!(["Review"]));
}

#[tokio::test]
async fn gateway_broker_powers_live_tutor_chat_and_review_formatting_with_bearer_auth() {
    const TOKEN: &str = "it-gateway-bearer-token";

    let (addr, models_hits, infer_hits) = mock_gateway::spawn(TOKEN).await;
    let config = GatewayConfig::from_url(&format!("http://{addr}"))
        .expect("gateway url")
        .with_token(SecretString::new(TOKEN).expect("secret token"));
    let broker = Arc::new(GatewayBroker::connect(config).await.expect("connect"));
    assert_eq!(models_hits.load(Ordering::SeqCst), 1);

    let (session, mut events) = Session::new();
    let script = Script::companion("Intro", "Guide the student toward the base case.");
    let live_broker = Arc::clone(&broker);
    let student = async {
        let mut cursor = Version::ZERO;
        loop {
            let changes = session.changes_since(cursor);
            cursor = changes.version();
            let frames = serde_json::to_value(changes.frames()).expect("frames");
            if frames.as_array().is_some_and(|list| list.len() >= 2) {
                break;
            }
            let _ = session.wait_for_changes(cursor).await;
        }
        session.say("Where do I start?").await.expect("say");
        loop {
            let changes = session.wait_for_changes(cursor).await;
            cursor = changes.version();
            let frames = serde_json::to_value(changes.frames()).expect("frames");
            let replied = frames.as_array().is_some_and(|list| {
                list.iter().any(|frame| {
                    frame["type"] == "chat"
                        && frame["state"] == "awaiting_input"
                        && frame["entries"][2]["text"] == "Start by checking the base case."
                })
            });
            if replied {
                break;
            }
        }
    };

    tokio::select! {
        biased;
        ended = run_with_broker(&session, &mut events, &script, Pace::Instant, live_broker) => {
            panic!("run_with_broker ended early: {ended:?}");
        }
        () = student => {}
    }

    let notes =
        json!([{"heading": "## Page 1 · Intro", "notes": ["Check the base case."]}]).to_string();
    let markdown = format_review_with_broker(broker.as_ref(), &notes)
        .await
        .expect("format review");
    assert_eq!(markdown, "## Page 1 · Intro\n\n- Check the base case.");
    assert_eq!(infer_hits.load(Ordering::SeqCst), 2);
}
