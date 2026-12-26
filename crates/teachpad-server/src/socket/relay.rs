//! The two halves of a connection share a lifetime. Ending either half
//! drops the other, including a blocked send or a pending student action.

use std::time::Duration;

use axum::extract::ws::Message;
use futures_util::{Sink, SinkExt, Stream, StreamExt, stream};
use teachpad_session::{Session, StudentFrame, Version};
use thiserror::Error;
use tokio::sync::watch;
use tokio::time::timeout;

const WRITE_LIMIT: Duration = Duration::from_secs(30);
const CLOSE_LIMIT: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ending {
    Stopping,
    ClientDisconnected,
    Error,
}

#[derive(Debug, Error)]
enum Failure {
    #[error("socket transport failed: {0}")]
    Transport(#[from] axum::Error),
    #[error("could not serialize a frame: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("client stopped reading")]
    Stalled,
}

pub(super) async fn run(
    mut outgoing: impl Sink<Message, Error = axum::Error> + Unpin,
    incoming: impl Stream<Item = Result<Message, axum::Error>> + Unpin,
    session: &Session,
    mut stopping: watch::Receiver<bool>,
) -> Ending {
    let result = tokio::select! {
        biased;
        // Dropping the signal sender also stops the connection.
        _ = stopping.wait_for(|stop| *stop) => Ok(Ending::Stopping),
        result = receive(incoming, session) => result,
        result = publish(&mut outgoing, session) => result,
    };
    match result {
        Ok(Ending::Stopping) => {
            // A final close is best effort even when the send buffer is full.
            let _ = timeout(CLOSE_LIMIT, outgoing.send(Message::Close(None))).await;
            Ending::Stopping
        }
        Ok(ending) => ending,
        Err(error) => {
            tracing::warn!(%error, "socket relay failed");
            Ending::Error
        }
    }
}

/// Pull the next snapshot only after sending the previous one. A slow
/// reader skips intermediate versions without accumulating a queue.
async fn publish(
    outgoing: &mut (impl Sink<Message, Error = axum::Error> + Unpin),
    session: &Session,
) -> Result<Ending, Failure> {
    let changes = stream::unfold(Version::ZERO, |cursor| async move {
        let batch = session.wait_for_changes(cursor).await;
        let next = batch.version();
        Some((batch, next))
    });
    let mut changes = std::pin::pin!(changes);
    while let Some(batch) = changes.next().await {
        for frame in batch.frames() {
            let message = Message::Text(serde_json::to_string(frame)?.into());
            timeout(WRITE_LIMIT, outgoing.send(message))
                .await
                .map_err(|_| Failure::Stalled)??;
        }
    }
    Ok(Ending::Stopping)
}

async fn receive(
    mut incoming: impl Stream<Item = Result<Message, axum::Error>> + Unpin,
    session: &Session,
) -> Result<Ending, Failure> {
    while let Some(message) = incoming.next().await {
        match message? {
            Message::Close(_) => break,
            Message::Text(text) => match serde_json::from_str::<StudentFrame>(&text) {
                Ok(frame) => {
                    if let Err(error) = session.submit(frame).await {
                        tracing::warn!(%error, "a student action was refused");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "an inbound frame could not be read and was skipped");
                }
            },
            // Axum handles control frames. The UI sends no binary frames.
            _ => {}
        }
    }
    Ok(Ending::ClientDisconnected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::sink;

    #[tokio::test(start_paused = true)]
    async fn a_stalled_writer_times_out_but_does_not_delay_shutdown() {
        for stop in [false, true] {
            let (session, _events) = Session::new();
            let (signal, stopping) = watch::channel(false);
            let (started, mut writing) = tokio::sync::mpsc::channel(1);
            let sink = sink::unfold((), |(), _| {
                let _ = started.try_send(());
                std::future::pending::<Result<(), axum::Error>>()
            });
            let relay = run(sink, stream::pending(), &session, stopping);
            let trigger = async {
                writing.recv().await.expect("initial snapshot started");
                if stop {
                    signal.send(true).expect("relay is watching");
                }
            };
            let start = tokio::time::Instant::now();
            let (ending, ()) = tokio::join!(relay, trigger);
            if stop {
                assert_eq!(ending, Ending::Stopping);
                assert!(start.elapsed() <= CLOSE_LIMIT);
            } else {
                assert_eq!(ending, Ending::Error);
                assert_eq!(start.elapsed(), WRITE_LIMIT);
            }
        }
    }

    #[tokio::test]
    async fn peer_close_and_transport_failure_have_distinct_endings() {
        let (_stop, stopping) = watch::channel(false);
        let (session, _events) = Session::new();
        for (input, expected) in [
            (Ok(Message::Close(None)), Ending::ClientDisconnected),
            (
                Err(axum::Error::new(std::io::Error::from(
                    std::io::ErrorKind::BrokenPipe,
                ))),
                Ending::Error,
            ),
        ] {
            let outgoing = sink::drain().sink_map_err(|never| match never {});
            let ending = run(outgoing, stream::iter([input]), &session, stopping.clone()).await;
            assert_eq!(ending, expected);
        }
    }
}
