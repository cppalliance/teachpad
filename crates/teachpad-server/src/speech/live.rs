//! A socket owns one take. Dropping it cancels outstanding recognition.
//! Keep previews off the shared lesson socket and out of the chat log.

use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use runvil_speech::{Error, Event};
use serde_json::json;
use tokio::time::timeout;

use super::Service;
use crate::app::AppState;

const BYTES_PER_SECOND: usize = 24_000 * 2;
const MAX_BYTES: usize = 120 * BYTES_PER_SECOND;

pub(super) async fn upgrade(State(mut state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.max_frame_size(BYTES_PER_SECOND)
        .max_message_size(BYTES_PER_SECOND)
        .on_upgrade(move |mut socket| async move {
            let _open = state.open;
            // First use can include a model download. A disconnected client
            // must also be able to abandon that wait.
            let result = tokio::select! {
                _ = state.stopping.wait_for(|stop| *stop) => return,
                result = timeout(Duration::from_mins(15), dictate(&mut socket, &state.speech)) => result,
            };
            if !matches!(result, Ok(Ok(()))) {
                let _ = timeout(Duration::from_secs(1), send(&mut socket, json!({"type":"error"}))).await;
            }
        })
}

async fn dictate(socket: &mut WebSocket, service: &Service) -> Result<(), ()> {
    let engine = tokio::select! {
        result = service.engine() => result.map_err(|_| ())?,
        _ = socket.recv() => return Err(()),
    };
    let mut session = engine.listen("").map_err(|_| ())?;
    send(socket, json!({"type":"ready"})).await?;
    let mut bytes = 0;
    let mut committed = false;
    loop {
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Binary(chunk))) if !committed => {
                    bytes += chunk.len();
                    let (pairs, remainder) = chunk.as_chunks::<2>();
                    if chunk.is_empty() || !remainder.is_empty() || bytes > MAX_BYTES {
                        return Err(());
                    }
                    let samples: Vec<_> = pairs.iter().copied().map(i16::from_le_bytes).collect();
                    session.append(&samples).await.map_err(|_| ())?;
                }
                Some(Ok(Message::Text(command))) if !committed && command == "commit" => {
                    match session.commit().await {
                        Ok(_) => committed = true,
                        Err(Error::NoInput | Error::TooShort { .. }) => {
                            return send(socket, json!({"type":"final","text":""})).await;
                        }
                        Err(_) => return Err(()),
                    }
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => (),
                Some(Ok(Message::Close(_))) | None => return Ok(()),
                _ => return Err(()),
            },
            event = session.recv() => match event {
                Ok(Event::Hypothesis(update)) => {
                    send(socket, json!({
                        "type": "hypothesis",
                        "revision": update.revision,
                        "stable": update.finalized + &update.agreed,
                        "tentative": update.tentative,
                    })).await?;
                }
                Ok(Event::Completed { transcript, .. }) if committed => {
                    return send(socket, json!({"type":"final","text":transcript.trim()})).await;
                }
                _ => return Err(()),
            },
        }
    }
}

async fn send(socket: &mut WebSocket, value: serde_json::Value) -> Result<(), ()> {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{router, testing};
    use crate::assets::UiSource;
    use futures_util::{SinkExt as _, StreamExt as _};
    use runvil_speech::test_fixtures::{ScriptedDecoder, ScriptedModelFactory, scripted_service};
    use tokio::sync::{mpsc, watch};
    use tokio_tungstenite::{connect_async, tungstenite::Message as Frame};

    #[tokio::test]
    async fn a_private_socket_previews_then_replaces_text_with_the_final_decode() {
        let preview = ScriptedDecoder::new();
        preview.push_text("a rough guess");
        let accurate = ScriptedDecoder::new();
        accurate.push_text("The final answer.");
        let workers = ScriptedModelFactory::new(preview).with_final(accurate);
        let speech = Service::default();
        speech
            .0
            .set(scripted_service(workers, 15, 30).expect("decoder"))
            .expect("fresh");
        let (_stop, stopping) = watch::channel(false);
        let (open, _closed) = mpsc::channel(1);
        let app = router(AppState {
            review_folder: None,
            library_folder: None,
            home: false,
            lesson: None,
            speech: speech.clone(),
            session: testing::session(),
            ui: UiSource::Embedded,
            open,
            stopping,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listen");
        let url = format!(
            "ws://{}/speech/live",
            listener.local_addr().expect("address")
        );
        let task = tokio::spawn(async move { axum::serve(listener, app).await });
        timeout(Duration::from_secs(5), async {
            let (mut client, _) = connect_async(&url).await.expect("connect");
            assert_eq!(
                client
                    .next()
                    .await
                    .expect("ready")
                    .expect("message")
                    .to_text()
                    .expect("json"),
                r#"{"type":"ready"}"#
            );
            client
                .send(Frame::Binary([0, 32].repeat(24_000).into()))
                .await
                .expect("audio");
            let message = client.next().await.expect("preview").expect("message");
            let update: serde_json::Value =
                serde_json::from_slice(&message.into_data()).expect("json");
            assert_eq!(update["type"], "hypothesis");
            assert_eq!(update["tentative"], "a rough guess");
            client
                .send(Frame::Text("commit".into()))
                .await
                .expect("commit");
            let message = client.next().await.expect("final").expect("message");
            let result: serde_json::Value =
                serde_json::from_slice(&message.into_data()).expect("json");
            assert_eq!(result, json!({"type":"final","text":"The final answer."}));

            let (mut bad, _) = connect_async(&url).await.expect("new take");
            bad.next().await.expect("ready").expect("message");
            bad.send(Frame::Binary(vec![1].into()))
                .await
                .expect("odd byte");
            assert_eq!(
                bad.next()
                    .await
                    .expect("error")
                    .expect("message")
                    .to_text()
                    .expect("json"),
                r#"{"type":"error"}"#
            );
        })
        .await
        .expect("speech response");
        task.abort();
        speech.shutdown().await;
    }
}
