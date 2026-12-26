//! One local decoder per server. A transcript goes only to the requesting
//! window, which keeps it as a draft until the student sends it.

mod live;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::routing::post;
use axum::{Json, Router};
use runvil_speech::{CancellationToken, Speech};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use tokio::time::timeout;

use crate::app::AppState;
use crate::error::Refusal;

pub(crate) const PATH: &str = "/speech";
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct Service(Arc<OnceCell<Speech>>);

impl Service {
    async fn transcribe(&self, wav: &[u8]) -> Result<String, Refusal> {
        // Reject unsupported input before triggering a first-use download.
        let reader = hound::WavReader::new(wav).map_err(|_| Refusal::InvalidAudio)?;
        let spec = reader.spec();
        if spec.channels != 1
            || spec.sample_rate != 16_000
            || spec.bits_per_sample != 16
            || spec.sample_format != hound::SampleFormat::Int
            || reader.duration() == 0
            || reader.len() as usize > wav.len() / 2
        {
            return Err(Refusal::InvalidAudio);
        }
        self.engine()
            .await?
            .transcribe(wav, "")
            .await
            .map_err(failure)
    }

    async fn engine(&self) -> Result<&Speech, Refusal> {
        self.0
            .get_or_try_init(|| async {
                let home = std::env::home_dir().ok_or(Refusal::SpeechUnavailable)?;
                let cancel = CancellationToken::new();
                let _guard = cancel.clone().drop_guard();
                Speech::prepare(&home.join(".runvil/speech"), |_| {}, cancel)
                    .await
                    .map_err(failure)
            })
            .await
    }

    pub(crate) async fn shutdown(&self) {
        if let Some(engine) = self.0.get()
            && let Err(error) = engine.shutdown().await
        {
            tracing::warn!(%error, "speech shutdown failed");
        }
    }
}

fn failure(error: runvil_speech::Error) -> Refusal {
    match error {
        runvil_speech::Error::InvalidAudio(_) | runvil_speech::Error::UnsupportedAudio { .. } => {
            Refusal::InvalidAudio
        }
        other => {
            tracing::warn!(%other, "local speech recognition failed");
            Refusal::SpeechUnavailable
        }
    }
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, post(transcribe))
        .route("/speech/live", axum::routing::get(live::upgrade))
}

async fn transcribe(
    State(mut state): State<AppState>,
    request: Request,
) -> Result<Json<Value>, Refusal> {
    let recognize = async {
        let wav = timeout(
            Duration::from_secs(30),
            axum::body::to_bytes(request.into_body(), MAX_BYTES),
        )
        .await
        .map_err(|_| Refusal::InvalidAudio)?
        .map_err(|_| Refusal::InvalidAudio)?;
        // Preparing uncached models can take much longer than an ordinary request.
        let text = timeout(Duration::from_secs(600), state.speech.transcribe(&wav))
            .await
            .map_err(|_| Refusal::SpeechUnavailable)??;
        Ok(Json(json!({ "text": text.trim() })))
    };
    tokio::select! {
        Ok(_) = state.stopping.wait_for(|stop| *stop) => Err(Refusal::SpeechUnavailable),
        result = recognize => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::{body_json, router};
    use axum::body::Body;
    use runvil_speech::test_fixtures::{ScriptedDecoder, ScriptedModelFactory, scripted_service};
    use std::io::Cursor;
    use tower::ServiceExt as _;

    #[tokio::test]
    async fn the_speech_route_rejects_foreign_origins_and_invalid_audio_before_preparation() {
        for (origin, mime, code) in [
            ("http://other.test", "audio/wav", "cross_site"),
            ("http://127.0.0.1", "text/plain", "not_wav"),
            ("http://127.0.0.1", "audio/wav", "invalid_audio"),
        ] {
            let request = axum::http::Request::post(PATH)
                .header("origin", origin)
                .header("host", "127.0.0.1")
                .header("content-type", mime)
                .body(Body::from("bad audio"))
                .expect("request");
            let response = router().oneshot(request).await.expect("response");
            assert_eq!(body_json(response).await["error"]["code"], code);
        }
    }

    #[tokio::test]
    async fn one_decoder_serves_separate_recordings() {
        let decoder = ScriptedDecoder::new();
        decoder.push_text("First draft");
        decoder.push_text("Second draft");
        let workers = ScriptedModelFactory::new(ScriptedDecoder::new()).with_final(decoder);
        let service = Service::default();
        service
            .0
            .set(scripted_service(workers, 15, 500).expect("decoder"))
            .expect("fresh cell");
        let mut bytes = Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut bytes, spec).expect("writer");
        writer.write_sample(100_i16).expect("sample");
        writer.finalize().expect("finish");
        for expected in ["First draft", "Second draft"] {
            assert_eq!(
                service
                    .transcribe(bytes.get_ref())
                    .await
                    .expect("transcribe"),
                expected
            );
        }
        service.shutdown().await;
    }
}
