//! The `/ws` socket: page and chat frames go down, student frames come up.
//!
//! The common request guard checks the origin before upgrade. The relay
//! owns both directions until shutdown, peer disconnect or error.

mod relay;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::response::Response;
use axum::routing::get;
use futures_util::StreamExt;

use crate::app::AppState;

/// The most bytes one inbound message may hold. A student frame is a line
/// of JSON, and an essay runs to a few thousand characters.
const MAX_INBOUND: usize = 64 * 1024;

/// The socket route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/ws", get(upgrade))
}

/// Upgrades `GET /ws` to a socket. An upgrade from a foreign origin is
/// refused, since older browsers leave the cross-site mark off an upgrade.
async fn upgrade(State(state): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_INBOUND)
        .max_frame_size(MAX_INBOUND)
        .on_upgrade(move |socket| async move {
            let _open = state.open;
            // The installer smoke test waits for this exact log message.
            tracing::info!("socket opened");
            let (outgoing, incoming) = socket.split();
            let ending = relay::run(outgoing, incoming, &state.session, state.stopping).await;
            tracing::info!(?ending, "socket closed");
        })
}
