//! One tutor per live session, routing inference through the Runvil daemon.

mod review;
mod turn;

pub use review::{ReviewError, format_review, format_review_with_broker};

use std::collections::BTreeMap;
use std::env;
use std::sync::Arc;
use std::time::Duration;

use runvil_context::InferenceBroker;
use runvil_host::client::{GatewayBroker, GatewayConfig};
use runvil_host::daemon::{DaemonConfig, DaemonError, ensure_running};
use runvil_types::{InferenceOptions, ModelId, SecretString};
use teachpad_session::{ChatState, QuizAnswer, Session, StudentEvent};

use crate::wording;

const MODEL_SERVER: &str = "gemini";
const MODEL_NAME: &str = "gemini-4-hydrogen";
const GATEWAY_URL_ENV: &str = "RUNVIL_GATEWAY_URL";
const GATEWAY_TOKEN_ENV: &str = "RUNVIL_GATEWAY_TOKEN";
const TURN_LIMIT: Duration = Duration::from_secs(90);

#[derive(Debug, thiserror::Error)]
pub(crate) enum ConnectError {
    #[error("could not start the Runvil daemon; install `runvil` on PATH or set RUNVIL_BIN")]
    DaemonLaunch(#[source] DaemonError),
    #[error("timed out waiting for the Runvil daemon; check `runvil service status`")]
    DaemonTimeout(#[source] DaemonError),
    #[error(
        "could not reach the Runvil daemon; start `runvil serve` or check `runvil service status`"
    )]
    DaemonUnreachable(#[source] DaemonError),
    #[error(
        "invalid Runvil gateway configuration; check RUNVIL_GATEWAY_URL and RUNVIL_GATEWAY_TOKEN"
    )]
    InvalidGateway(#[source] Box<runvil_types::Error>),
    #[error("could not reach the Runvil gateway; ensure `runvil serve` is running")]
    GatewayUnreachable(#[source] Box<runvil_types::Error>),
}

impl ConnectError {
    fn from_daemon(source: DaemonError) -> Self {
        match source {
            DaemonError::LaunchFailed(_) => Self::DaemonLaunch(source),
            DaemonError::Timeout(_) => Self::DaemonTimeout(source),
            _ => Self::DaemonUnreachable(source),
        }
    }

    pub(crate) const fn notice(&self) -> &'static str {
        match self {
            Self::DaemonLaunch(_) => wording::DAEMON_LAUNCH,
            Self::DaemonTimeout(_) => wording::DAEMON_TIMEOUT,
            Self::DaemonUnreachable(_) => wording::DAEMON_UNREACHABLE,
            Self::InvalidGateway(_) => wording::GATEWAY_CONFIG,
            Self::GatewayUnreachable(_) => wording::GATEWAY_UNREACHABLE,
        }
    }
}

pub(crate) fn model_id() -> Result<ModelId, runvil_types::Error> {
    ModelId::new(MODEL_SERVER, MODEL_NAME)
}

pub(crate) fn model_options() -> InferenceOptions {
    InferenceOptions::default().with_effort("low")
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

pub(crate) async fn connect_default_broker() -> Result<GatewayBroker, ConnectError> {
    let gateway_url = env::var(GATEWAY_URL_ENV).ok();
    let gateway_token = env::var(GATEWAY_TOKEN_ENV).ok();
    connect_broker_with(
        gateway_url.as_deref(),
        gateway_token.as_deref(),
        &DaemonConfig::default(),
    )
    .await
}

pub(crate) async fn connect_broker_with(
    gateway_url: Option<&str>,
    gateway_token: Option<&str>,
    daemon: &DaemonConfig,
) -> Result<GatewayBroker, ConnectError> {
    let config = if let Some(url) = non_empty(gateway_url) {
        let mut cfg = GatewayConfig::from_url(url)
            .map_err(|err| ConnectError::InvalidGateway(Box::new(err)))?;
        if let Some(raw_token) = non_empty(gateway_token) {
            let token = SecretString::new(raw_token)
                .map_err(|err| ConnectError::InvalidGateway(Box::new(err)))?;
            cfg = cfg.with_token(token);
        }
        cfg
    } else {
        let info = ensure_running(daemon)
            .await
            .map_err(ConnectError::from_daemon)?;
        let token = SecretString::new(&info.token)
            .map_err(|err| ConnectError::InvalidGateway(Box::new(err)))?;
        GatewayConfig::from_url(&info.base_url())
            .map_err(|err| ConnectError::InvalidGateway(Box::new(err)))?
            .with_token(token)
    };
    GatewayBroker::connect(config)
        .await
        .map_err(|err| ConnectError::GatewayUnreachable(Box::new(err)))
}

#[derive(Default)]
enum BrokerSource {
    #[default]
    Default,
    Fixed(Arc<dyn InferenceBroker>),
    #[cfg(test)]
    Configured {
        gateway_url: Option<String>,
        gateway_token: Option<String>,
        daemon: DaemonConfig,
    },
}

#[derive(Default)]
pub(crate) struct Tutor {
    source: BrokerSource,
    broker: Option<Arc<dyn InferenceBroker>>,
    pending: BTreeMap<String, StudentEvent>,
}

impl Tutor {
    pub(crate) fn with_broker(broker: Arc<dyn InferenceBroker>) -> Self {
        Self {
            source: BrokerSource::Fixed(broker),
            broker: None,
            pending: BTreeMap::new(),
        }
    }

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
        // Reconnect after a failure so a restarted daemon or updated credential works.
        self.broker = None;
        working.1 = ChatState::Unavailable;
        session.notice(problem);
        if let StudentEvent::QuizAnswered { quiz, .. } = &event {
            let id = quiz.to_string();
            session.notice(&wording::retry(&id));
            self.pending.insert(id, event);
        }
    }

    async fn resolve_broker(&mut self) -> Result<Arc<dyn InferenceBroker>, &'static str> {
        if let BrokerSource::Fixed(broker) = &self.source {
            return Ok(Arc::clone(broker));
        }
        if let Some(broker) = &self.broker {
            return Ok(Arc::clone(broker));
        }
        let connected = match &self.source {
            BrokerSource::Default => connect_default_broker().await,
            BrokerSource::Fixed(broker) => return Ok(Arc::clone(broker)),
            #[cfg(test)]
            BrokerSource::Configured {
                gateway_url,
                gateway_token,
                daemon,
            } => {
                connect_broker_with(gateway_url.as_deref(), gateway_token.as_deref(), daemon).await
            }
        };
        match connected {
            Ok(broker) => {
                let shared: Arc<dyn InferenceBroker> = Arc::new(broker);
                self.broker = Some(Arc::clone(&shared));
                Ok(shared)
            }
            Err(error) => {
                tracing::warn!(%error, "cannot connect to Runvil daemon");
                Err(error.notice())
            }
        }
    }

    async fn respond(
        &mut self,
        session: &Session,
        event: &StudentEvent,
    ) -> Result<(), &'static str> {
        let broker = self.resolve_broker().await?;
        turn::run(broker.as_ref(), session, event).await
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
    //! Drive `GatewayBroker` and `host_daemon::ensure_running` against a local mock Runvil daemon.
    use std::error::Error as _;
    use std::num::NonZeroU32;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use axum::http::{HeaderMap, StatusCode, header};
    use axum::response::{IntoResponse, Response};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use runvil_context::{InferenceResponse, SharedItem};
    use runvil_host::client::{
        GatewayErrorResponse, InferWireEvent, InferWireRequest, ModelsListResponse, ROUTE_INFER,
        ROUTE_MODELS, encode_sse_event,
    };
    use runvil_host::daemon::{DaemonInfo, HealthSnapshot, write_daemon_file};
    use runvil_types::{
        ErrorCode, InferenceStopReason, MessageBlock, MessageRole, ModelCatalog, ModelDescriptor,
        ProviderReplayData, StreamBlockPosition, StreamDelta, StreamEvent, ThinkingSupport,
        ToolCall,
    };
    use serde_json::{Value, json};
    use teachpad_session::{StudentEvents, Version};
    use tempfile::TempDir;
    use tokio::sync::mpsc;

    use super::*;

    const TEST_TOKEN: &str = "teachpad-test-bearer-token";

    enum MockReply {
        Response(Box<InferenceResponse>),
        Error(StatusCode, runvil_types::Error),
    }

    struct MockDaemon {
        port: u16,
        requests: mpsc::Receiver<InferWireRequest>,
        models_calls: Arc<AtomicUsize>,
        health_calls: Arc<AtomicUsize>,
    }

    fn text_reply(text: &str) -> MockReply {
        MockReply::Response(Box::new(
            InferenceResponse::text(MODEL_NAME, text).expect("text response"),
        ))
    }

    fn tool_call_reply(
        id: &str,
        name: &str,
        args: Value,
        replay: Option<ProviderReplayData>,
    ) -> MockReply {
        let call = ToolCall::from_parts(id, name, args).expect("tool call");
        let mut block = MessageBlock::tool_call(call);
        if let Some(replay) = replay {
            block = block.with_replay(replay);
        }
        let response = InferenceResponse::new(
            MODEL_NAME,
            vec![SharedItem::new(MessageRole::Assistant, vec![block])],
            InferenceStopReason::ToolCalls,
        )
        .expect("tool response");
        MockReply::Response(Box::new(response))
    }

    fn hydrogen_models_response() -> ModelsListResponse {
        let descriptor = ModelDescriptor::new(
            model_id().expect("model id"),
            "Gemini 4 Hydrogen",
            NonZeroU32::new(65_536),
            ThinkingSupport::Switchable,
        )
        .with_provider("gemini")
        .with_effort_levels(vec!["low".into(), "high".into()])
        .with_default_effort("low");
        let catalog = ModelCatalog::new([descriptor]).expect("catalog");
        ModelsListResponse::from_catalog(&catalog)
    }

    fn authorized(headers: &HeaderMap, expected: &str) -> bool {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            == Some(format!("Bearer {expected}").as_str())
    }

    async fn spawn_mock_daemon(
        replies: Vec<MockReply>,
        models_status: StatusCode,
        expected_token: &'static str,
        pid: u32,
    ) -> MockDaemon {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (sent, requests) = mpsc::channel(16);
        let replies = Arc::new(Mutex::new(replies.into_iter()));
        let models_calls = Arc::new(AtomicUsize::new(0));
        let health_calls = Arc::new(AtomicUsize::new(0));

        let health_counter = Arc::clone(&health_calls);
        let health_route = get(move || {
            let health_counter = Arc::clone(&health_counter);
            async move {
                health_counter.fetch_add(1, Ordering::SeqCst);
                Json(HealthSnapshot {
                    status: "ok".into(),
                    version: "99.0.0".into(),
                    build_id: "test-build".into(),
                    pid,
                    active_jobs: 0,
                    uptime_secs: 1,
                })
            }
        });

        let models_counter = Arc::clone(&models_calls);
        let models_route = get(move |headers: HeaderMap| {
            let models_counter = Arc::clone(&models_counter);
            async move {
                models_counter.fetch_add(1, Ordering::SeqCst);
                if !authorized(&headers, expected_token) {
                    return (
                        StatusCode::UNAUTHORIZED,
                        Json(GatewayErrorResponse::new(runvil_types::Error::specific(
                            ErrorCode::Rejected,
                            "missing or invalid bearer token",
                        ))),
                    )
                        .into_response();
                }
                if models_status != StatusCode::OK {
                    return (
                        models_status,
                        Json(GatewayErrorResponse::new(runvil_types::Error::unavailable())),
                    )
                        .into_response();
                }
                (StatusCode::OK, Json(hydrogen_models_response())).into_response()
            }
        });

        let infer_route = post(
            move |headers: HeaderMap, Json(wire): Json<InferWireRequest>| {
                let sent = sent.clone();
                let replies = Arc::clone(&replies);
                async move {
                    if !authorized(&headers, expected_token) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(GatewayErrorResponse::new(runvil_types::Error::specific(
                                ErrorCode::Rejected,
                                "missing or invalid bearer token",
                            ))),
                        )
                            .into_response();
                    }
                    let next = replies
                        .lock()
                        .expect("replies lock")
                        .next()
                        .expect("expected inference call");
                    let stream = wire.stream;
                    sent.send(wire).await.expect("capture wire request");
                    render_infer_reply(next, stream)
                }
            },
        );

        let app = Router::new()
            .route("/health", health_route)
            .route(ROUTE_MODELS, models_route)
            .route(ROUTE_INFER, infer_route);
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        MockDaemon {
            port,
            requests,
            models_calls,
            health_calls,
        }
    }

    fn render_infer_reply(reply: MockReply, stream: bool) -> Response {
        match reply {
            MockReply::Error(status, err) => {
                (status, Json(GatewayErrorResponse::new(err))).into_response()
            }
            MockReply::Response(response) if stream => {
                let mut body = String::new();
                let visible = response.visible_text();
                if !visible.is_empty() {
                    let preview = InferWireEvent::Event(StreamEvent::BlockDelta {
                        at: StreamBlockPosition {
                            message: 0,
                            block: 0,
                        },
                        piece: StreamDelta::Text(visible),
                    });
                    body.push_str(&encode_sse_event(&preview).expect("encode preview"));
                }
                let done = InferWireEvent::Response(response);
                body.push_str(&encode_sse_event(&done).expect("encode response"));
                ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
            }
            MockReply::Response(response) => (StatusCode::OK, Json(*response)).into_response(),
        }
    }

    async fn fixture(
        replies: Vec<MockReply>,
    ) -> (Tutor, mpsc::Receiver<InferWireRequest>, TempDir) {
        let dir = TempDir::new().expect("tempdir");
        let pid = std::process::id();
        let daemon = spawn_mock_daemon(replies, StatusCode::OK, TEST_TOKEN, pid).await;
        let info = DaemonInfo {
            port: daemon.port,
            pid,
            token: TEST_TOKEN.into(),
            version: "99.0.0".into(),
            build_id: "test-build".into(),
            started_at: "2026-12-31T00:00:00Z".into(),
        };
        write_daemon_file(dir.path(), &info).expect("write daemon.json");
        let daemon_cfg = DaemonConfig {
            port: daemon.port,
            run_dir: Some(dir.path().to_path_buf()),
            exe_path: Some(dir.path().join("unused-runvil")),
            ..DaemonConfig::default()
        };
        let tutor = Tutor {
            source: BrokerSource::Configured {
                gateway_url: None,
                gateway_token: None,
                daemon: daemon_cfg,
            },
            broker: None,
            pending: BTreeMap::new(),
        };
        (tutor, daemon.requests, dir)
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
    async fn discovers_live_daemon_and_authenticates_models_and_infer_requests() {
        let dir = TempDir::new().expect("tempdir");
        let pid = std::process::id();
        let mut daemon = spawn_mock_daemon(
            vec![text_reply("Hello from Runvil daemon.")],
            StatusCode::OK,
            TEST_TOKEN,
            pid,
        )
        .await;
        let info = DaemonInfo {
            port: daemon.port,
            pid,
            token: TEST_TOKEN.into(),
            version: "99.0.0".into(),
            build_id: "test-build".into(),
            started_at: "2026-12-31T00:00:00Z".into(),
        };
        write_daemon_file(dir.path(), &info).expect("write daemon.json");
        let daemon_cfg = DaemonConfig {
            port: daemon.port,
            run_dir: Some(dir.path().to_path_buf()),
            exe_path: Some(dir.path().join("never-spawned")),
            ..DaemonConfig::default()
        };
        let mut tutor = Tutor {
            source: BrokerSource::Configured {
                gateway_url: None,
                gateway_token: None,
                daemon: daemon_cfg,
            },
            broker: None,
            pending: BTreeMap::new(),
        };
        let (session, mut events) = Session::new();
        session.say("Hi daemon").await.expect("say");
        answer(&mut tutor, &session, &mut events).await;

        assert!(daemon.health_calls.load(Ordering::SeqCst) >= 1);
        assert_eq!(daemon.models_calls.load(Ordering::SeqCst), 1);
        let wire = daemon.requests.try_recv().expect("infer call");
        assert!(wire.stream);
        assert_eq!(wire.request.model(), &model_id().expect("model id"));
        assert_eq!(wire.request.options(), &model_options());
        assert_eq!(
            frames(&session)[0]["entries"][1]["text"],
            "Hello from Runvil daemon."
        );
    }

    #[tokio::test]
    async fn gateway_url_and_token_override_skips_daemon_discovery() {
        let dir = TempDir::new().expect("tempdir");
        let mut daemon = spawn_mock_daemon(
            vec![text_reply("Routed via explicit gateway.")],
            StatusCode::OK,
            TEST_TOKEN,
            std::process::id(),
        )
        .await;
        let base_url = format!("http://127.0.0.1:{}", daemon.port);
        let daemon_cfg = DaemonConfig {
            port: 0,
            run_dir: Some(dir.path().to_path_buf()),
            exe_path: Some(dir.path().join("missing-runvil")),
            ..DaemonConfig::default()
        };
        let broker = connect_broker_with(Some(&base_url), Some(TEST_TOKEN), &daemon_cfg)
            .await
            .expect("explicit gateway connects");
        assert_eq!(daemon.health_calls.load(Ordering::SeqCst), 0);
        assert_eq!(daemon.models_calls.load(Ordering::SeqCst), 1);
        assert_eq!(broker.catalog().models().len(), 1);

        let mut tutor = Tutor::with_broker(Arc::new(broker));
        let (session, mut events) = Session::new();
        session.say("Ping").await.expect("say");
        answer(&mut tutor, &session, &mut events).await;
        let wire = daemon.requests.try_recv().expect("infer call");
        assert_eq!(wire.request.model(), &model_id().expect("model id"));
        assert_eq!(
            frames(&session)[0]["entries"][1]["text"],
            "Routed via explicit gateway."
        );
    }

    #[tokio::test]
    async fn surfaces_actionable_error_when_daemon_cannot_be_launched() {
        let dir = TempDir::new().expect("tempdir");
        let daemon_cfg = DaemonConfig {
            port: 0,
            run_dir: Some(dir.path().to_path_buf()),
            exe_path: Some(dir.path().join("missing-runvil-binary")),
            ..DaemonConfig::default()
        };
        let error = connect_broker_with(None, None, &daemon_cfg)
            .await
            .expect_err("missing runvil binary must fail");
        assert!(matches!(error, ConnectError::DaemonLaunch(_)), "{error:?}");
        assert!(error.to_string().contains("runvil"));
        assert!(error.source().is_some());

        let mut tutor = Tutor {
            source: BrokerSource::Configured {
                gateway_url: None,
                gateway_token: None,
                daemon: daemon_cfg,
            },
            broker: None,
            pending: BTreeMap::new(),
        };
        let (session, mut events) = Session::new();
        session.say("Help me").await.expect("say");
        answer(&mut tutor, &session, &mut events).await;
        let chat = &frames(&session)[0];
        assert_eq!(chat["state"], "unavailable");
        assert_eq!(chat["entries"][1]["kind"], "notice");
        assert_eq!(chat["entries"][1]["text"], wording::DAEMON_LAUNCH);
    }

    #[tokio::test]
    async fn surfaces_actionable_error_when_gateway_is_unreachable_or_rejects_auth() {
        let dir = TempDir::new().expect("tempdir");
        let pid = std::process::id();
        let daemon = spawn_mock_daemon(vec![], StatusCode::OK, TEST_TOKEN, pid).await;
        // Write a mismatched token so GET /v1/models rejects with 401.
        let info = DaemonInfo {
            port: daemon.port,
            pid,
            token: "wrong-token".into(),
            version: "99.0.0".into(),
            build_id: "test-build".into(),
            started_at: "2026-12-31T00:00:00Z".into(),
        };
        write_daemon_file(dir.path(), &info).expect("write daemon.json");
        let daemon_cfg = DaemonConfig {
            port: daemon.port,
            run_dir: Some(dir.path().to_path_buf()),
            exe_path: Some(dir.path().join("unused-runvil")),
            ..DaemonConfig::default()
        };
        let err = connect_broker_with(None, None, &daemon_cfg)
            .await
            .expect_err("unauthorized gateway must fail");
        assert!(
            matches!(err, ConnectError::GatewayUnreachable(_)),
            "{err:?}"
        );
        assert!(err.to_string().contains("runvil serve"));
        assert!(err.source().is_some());

        // Invalid gateway URL also returns a typed config error without panicking.
        let bad_url = connect_broker_with(Some("not-a-url"), None, &daemon_cfg)
            .await
            .expect_err("invalid gateway URL must fail");
        assert!(
            matches!(bad_url, ConnectError::InvalidGateway(_)),
            "{bad_url:?}"
        );
        assert!(bad_url.to_string().contains("RUNVIL_GATEWAY_URL"));
        assert_eq!(bad_url.notice(), wording::GATEWAY_CONFIG);
    }

    #[tokio::test]
    async fn provider_unavailable_from_gateway_prompts_runvil_login() {
        let (mut tutor, _calls, _dir) = fixture(vec![MockReply::Error(
            StatusCode::SERVICE_UNAVAILABLE,
            runvil_types::Error::unavailable(),
        )])
        .await;
        let (session, mut events) = Session::new();
        session.say("Explain this").await.expect("say");
        answer(&mut tutor, &session, &mut events).await;
        let chat = &frames(&session)[0];
        assert_eq!(chat["state"], "unavailable");
        assert_eq!(chat["entries"][1]["text"], wording::SETUP);
        assert!(tutor.broker.is_none());
    }

    #[tokio::test]
    async fn reads_an_earlier_page_and_remembers_the_exchange_on_regenerate() {
        let replay = ProviderReplayData {
            provider: "gemini".into(),
            format: "thought_signature".into(),
            payload: json!("c2lnXzE="),
        };
        let (mut tutor, mut calls, _dir) = fixture(vec![
            tool_call_reply("call-1", "read_page", json!({"page": 1}), Some(replay)),
            text_reply("First explanation."),
            text_reply("Another approach."),
        ])
        .await;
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
        assert_eq!(first.request.options(), &model_options());
        let first_json = serde_json::to_string(&first).expect("serialize first");
        assert!(first_json.contains("Today"));
        assert!(!first_json.contains("Earlier topic"));

        let second = calls.try_recv().expect("tool follow-up");
        let second_json = serde_json::to_string(&second).expect("serialize second");
        assert!(second_json.contains("Earlier topic"));
        assert!(second_json.contains("c2lnXzE="));

        session.regenerate().await.expect("regenerate");
        answer(&mut tutor, &session, &mut events).await;
        let third = calls.try_recv().expect("regeneration");
        let third_json = serde_json::to_string(&third).expect("serialize third");
        assert!(third_json.contains("First explanation."));
        assert_eq!(
            frames(&session)[2]["entries"][2]["text"],
            "Another approach."
        );
    }

    #[tokio::test]
    async fn each_queued_message_carries_its_own_page_without_adding_it_to_chat() {
        let (mut tutor, mut calls, _dir) = fixture(vec![
            text_reply("First."),
            text_reply("Second."),
            text_reply("Third."),
            text_reply("Fourth."),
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
            let system = call.request.messages()[0].visible_text();
            let user = call.request.messages()[1].visible_text();
            assert!(system.contains(&format!("Advice-{id}")), "{call:?}");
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
        let plain_json = serde_json::to_string(&calls.try_recv().expect("plain request"))
            .expect("serialize plain");
        for text in [plain_json, json!(frames(&session)).to_string()] {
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
        let (mut tutor, mut calls, _dir) =
            fixture(vec![text_reply(markdown), text_reply(" ")]).await;
        let broker = tutor.resolve_broker().await.expect("configured fixture");
        assert_eq!(
            format_review_with_broker(broker.as_ref(), &notes)
                .await
                .expect("review"),
            markdown
        );
        let call = calls.try_recv().expect("formatter request");
        assert!(!call.stream);
        assert_eq!(call.request.options(), &model_options());
        assert!(call.request.tools().is_empty(), "{call:?}");
        assert_eq!(call.request.messages()[1].visible_text(), notes);
        assert!(
            call.request.messages()[0]
                .visible_text()
                .contains("Copy each heading exactly once")
        );
        assert!(
            format_review_with_broker(broker.as_ref(), &notes)
                .await
                .is_err()
        );
        assert!(format_review("[]").await.is_err());
        assert!(format_review("invalid").await.is_err());
    }

    #[tokio::test]
    async fn a_failed_grade_can_be_retried_without_a_second_submission() {
        let (mut tutor, mut calls, _dir) = fixture(vec![
            tool_call_reply(
                "grade-1",
                "grade",
                json!({"quiz":"b2","verdict":"correct","feedback":"wrong target"}),
                None,
            ),
            tool_call_reply(
                "grade-2",
                "grade",
                json!({"verdict":"correct","feedback":"Exactly four."}),
                None,
            ),
        ])
        .await;
        let (session, mut events) = Session::new();
        session.apply("new_page", &json!({})).expect("page");
        session
            .apply("short_answer", &json!({"question":"Two plus two?"}))
            .expect("quiz");
        session
            .answer_text(serde_json::from_value(json!("b1")).expect("id"), "4")
            .await
            .expect("answer");
        answer(&mut tutor, &session, &mut events).await;
        assert_eq!(
            frames(&session)[0]["page"]["blocks"][0]["status"],
            "submitted"
        );
        assert_eq!(frames(&session)[1]["state"], "unavailable");
        // Verify grading requests do not stream preview text and that reconnect works on retry.
        assert!(!calls.try_recv().expect("first grade call").stream);
        session.say("retry b1").await.expect("retry");
        answer(&mut tutor, &session, &mut events).await;
        assert!(!calls.try_recv().expect("retry grade call").stream);
        let quiz = &frames(&session)[0]["page"]["blocks"][0];
        assert_eq!(quiz["status"], "right", "{quiz}");
        assert_eq!(quiz["feedback"], "Exactly four.");
        assert_eq!(quiz["attempts"], 1);
    }

    #[tokio::test]
    async fn dropping_an_unfinished_turn_releases_the_composer() {
        let (mut tutor, _calls, _dir) = fixture(vec![text_reply("Too late.")]).await;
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
