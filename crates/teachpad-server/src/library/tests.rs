//! Exercise both ends of the release protocol without network access.
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::Request;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use tower::ServiceExt as _;

use super::*;
use crate::app::testing::{body_json, body_text, session};
use crate::assets::UiSource;

fn listing(bytes: &[u8]) -> Value {
    json!({
        "id": "example", "title": "Preview", "summary": "Summary", "author": "Author",
        "estimatedMinutes": 10, "level": "Beginner", "style": "serif", "accent": "#123456",
        "cover": "cover.jpg", "archive": "pack.teachpad", "bytes": bytes.len(),
        "updatedAt":"2026-12-20T00:00:00Z",
        "sha1": format!("{:x}", sha1::Sha1::digest(bytes)),
        "coverSha256": format!("{:x}", Sha256::digest(b"cover bytes")),
        "sha256": format!("{:x}", Sha256::digest(bytes))
    })
}

async fn host(
    folder: &std::path::Path,
    rows: Value,
    bytes: Vec<u8>,
    downloads: Arc<AtomicUsize>,
) -> Router {
    let fixture = Router::new()
        .route(
            "/manifest.json",
            get(move || async move { Json(json!({"lessons":rows})) }),
        )
        .route("/cover.jpg", get(|| async { "cover bytes" }))
        .route(
            "/pack.teachpad",
            get(move || async move {
                let mut bytes = bytes;
                // A corrupt first response has exactly the expected length.
                if downloads.fetch_add(1, Ordering::SeqCst) == 0 {
                    bytes[0] ^= 1;
                }
                bytes
            }),
        );
    serve_fixture(folder, fixture).await
}

async fn serve_fixture(folder: &std::path::Path, fixture: Router) -> Router {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("test listener");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        axum::serve(listener, fixture).await.expect("fixture");
    });
    build(state(), Store::fixture(folder, base))
}

pub(super) fn state() -> AppState {
    let (_stop, stopping) = watch::channel(false);
    let (open, _closed) = mpsc::channel(1);
    AppState {
        review_folder: None,
        library_folder: None,
        home: true,
        lesson: None,
        speech: crate::speech::Service::default(),
        session: session(),
        ui: UiSource::Embedded,
        stopping,
        open,
    }
}

async fn request(app: &Router, path: &str) -> Response {
    let request = if path.starts_with("/api/lessons/") {
        Request::post(path).header(header::CONTENT_TYPE, "application/json")
    } else {
        Request::get(path)
    };
    app.clone()
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

#[tokio::test]
async fn catalog_accepts_an_empty_release_but_rejects_unsafe_or_ambiguous_listings() {
    let row = listing(b"data");
    let mut bad = row.clone();
    bad["archive"] = json!("../escape.teachpad");
    for (rows, expected) in [
        (json!([]), StatusCode::OK),
        (json!([bad]), StatusCode::BAD_GATEWAY),
        (json!([row, row]), StatusCode::BAD_GATEWAY),
    ] {
        let dir = tempfile::tempdir().expect("cache");
        let app = host(dir.path(), rows, vec![1], Arc::default()).await;
        assert_eq!(request(&app, "/api/catalog").await.status(), expected);
    }
}

#[tokio::test]
async fn sync_retries_corrupt_downloads_and_opens_verified_files_without_redownloading() {
    let bytes = pack::tests::archive("web/index.html", "web/image.png").into_inner();
    let row = listing(&bytes);
    let digest = row["sha256"].as_str().expect("digest");
    let play = format!("/play/{digest}/");
    let open = format!("/api/lessons/{digest}");
    let count = Arc::new(AtomicUsize::new(0));
    let dir = tempfile::tempdir().expect("cache");
    let app = host(dir.path(), json!([row]), bytes, count.clone()).await;
    assert_eq!(request(&app, &open).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        request(&app, "/api/catalog").await.status(),
        StatusCode::BAD_GATEWAY
    );
    assert!(!dir.path().join("manifest.json").exists());
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    let cover = request(&app, &format!("/api/covers/{digest}")).await;
    assert_eq!(cover.headers()[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(body_text(cover).await, "cover bytes");
    assert_eq!(
        request(&app, "/api/lessons/unknown").await.status(),
        StatusCode::NOT_FOUND
    );
    let foreign = Request::post(&open)
        .header(header::ORIGIN, "https://example.com")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::empty())
        .expect("request");
    assert_eq!(
        app.clone()
            .oneshot(foreign)
            .await
            .expect("blocked")
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&app, &play).await.headers()[header::LOCATION],
        "/home"
    );
    let (first, second) = tokio::join!(request(&app, &open), request(&app, &open));
    assert_eq!(first.status(), StatusCode::NO_CONTENT);
    assert_eq!(second.status(), StatusCode::NO_CONTENT);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    let page = body_text(request(&app, &play).await).await;
    assert!(page.contains("teachpad-lesson"));
    assert!(!page.contains("teachpad-home"));
    let entry = format!("{play}lesson/web/index.html");
    assert_eq!(
        request(&app, &format!("{play}lesson")).await.headers()[header::LOCATION],
        entry
    );
    let html = request(&app, &entry).await;
    assert!(
        html.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .expect("policy")
            .contains("sandbox")
    );
    assert!(body_text(html).await.contains("image.png"));
    assert_eq!(
        request(&app, &format!("{play}lesson/plan.json"))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn cold_start_repairs_disk_corruption_and_keeps_the_last_verified_catalog_when_offline() {
    let dir = tempfile::tempdir().expect("cache");
    let bytes = pack::tests::archive("web/index.html", "web/image.png").into_inner();
    let row = listing(&bytes);
    let file = dir.path().join(format!(
        "{}.teachpad",
        row["sha256"].as_str().expect("digest")
    ));
    let count = Arc::new(AtomicUsize::new(1));
    let app = host(dir.path(), json!([row]), bytes.clone(), count.clone()).await;
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    std::fs::write(&file, b"bad").expect("damage archive");
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    assert_eq!(count.load(Ordering::SeqCst), 3);
    assert_eq!(std::fs::read(&file).expect("repaired"), bytes);
    let mut older = row.clone();
    older["updatedAt"] = json!("2026-12-19T00:00:00Z");
    older["sha256"] = json!("a".repeat(64));
    let stale = host(dir.path(), json!([older]), bytes.clone(), count.clone()).await;
    let stayed = body_json(request(&stale, "/api/catalog").await).await;
    assert_eq!(stayed["lessons"][0]["sha256"], row["sha256"]);
    assert_eq!(stayed["offline"], false);
    let offline = build(
        state(),
        Store::fixture(dir.path(), "http://127.0.0.1:0".to_owned()),
    );
    let saved = body_json(request(&offline, "/api/catalog").await).await;
    assert_eq!(saved["offline"], true);
    let path = format!("/api/lessons/{}", row["sha256"].as_str().expect("digest"));
    assert_eq!(
        request(&offline, &path).await.status(),
        StatusCode::NO_CONTENT
    );
    std::fs::write(&file, b"bad").expect("damage again");
    assert_eq!(
        request(&offline, "/api/catalog").await.status(),
        StatusCode::BAD_GATEWAY
    );
}

#[tokio::test]
async fn sync_fetches_every_pack_and_keeps_the_previous_library_during_an_incomplete_update() {
    let dir = tempfile::tempdir().expect("cache");
    let first = pack::tests::archive("web/index.html", "web/image.png").into_inner();
    let second =
        pack::tests::named_archive("second", "web/index.html", "web/image.png").into_inner();
    let replacement =
        pack::tests::named_archive("second", "web/index.html", "web/updated.png").into_inner();
    let mut old = listing(&second);
    old["id"] = json!("second");
    old["archive"] = json!("second.teachpad");
    let mut latest = listing(&replacement);
    latest["id"] = json!("second");
    latest["updatedAt"] = json!("2026-12-21T00:00:00Z");
    latest["archive"] = json!("latest.teachpad");
    let original = listing(&first);
    let current = json!({"lessons":[original,old]});
    let update = json!({"lessons":[listing(&first),latest]});
    let initial = Router::new()
        .route("/manifest.json", get(move || async move { Json(current) }))
        .route("/cover.jpg", get(|| async { "cover bytes" }))
        .route("/pack.teachpad", get(move || async move { first }))
        .route("/second.teachpad", get(move || async move { second }));
    let app = serve_fixture(dir.path(), initial).await;
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    for row in [original, old.clone()] {
        let path = dir.path().join(format!(
            "{}.teachpad",
            row["sha256"].as_str().expect("digest")
        ));
        assert!(path.is_file());
    }

    let updated = Router::new().route("/manifest.json", get(move || async move { Json(update) }));
    let interrupted = serve_fixture(dir.path(), updated.clone()).await;
    let fallback = body_json(request(&interrupted, "/api/catalog").await).await;
    assert_eq!(fallback["offline"], true);
    assert_eq!(fallback["lessons"][1]["sha256"], old["sha256"]);
    // The server only needs to have the new asset for a successful retry.
    let retry = serve_fixture(
        dir.path(),
        updated.route("/latest.teachpad", get(move || async move { replacement })),
    )
    .await;
    let complete = body_json(request(&retry, "/api/catalog").await).await;
    assert_eq!(complete["offline"], false);
    assert_eq!(complete["lessons"][1]["sha256"], latest["sha256"]);
}

#[tokio::test]
async fn development_folder_uses_only_the_local_build_and_checks_both_digests() {
    let dir = tempfile::tempdir().expect("local");
    let bytes = pack::tests::archive("web/index.html", "web/image.png").into_inner();
    let row = listing(&bytes);
    let file = dir.path().join("manifest.json");
    std::fs::write(dir.path().join("pack.teachpad"), bytes).expect("local archive");
    std::fs::write(dir.path().join("cover.jpg"), b"cover bytes").expect("local cover");
    let app = routes(AppState {
        library_folder: Some(dir.path().into()),
        ..state()
    });
    for field in ["sha1", "sha256", "coverSha256", "updatedAt"] {
        let mut invalid = row.clone();
        invalid[field] = json!("0".repeat(row[field].as_str().expect("field").len()));
        std::fs::write(&file, json!({"lessons":[invalid]}).to_string()).expect("bad manifest");
        assert_eq!(
            request(&app, "/api/catalog").await.status(),
            StatusCode::BAD_GATEWAY
        );
    }
    let manifest = json!({"lessons":[row]}).to_string();
    std::fs::write(&file, &manifest).expect("manifest");
    assert_eq!(request(&app, "/api/catalog").await.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(file).expect("unchanged manifest"),
        manifest
    );
    assert_eq!(
        std::fs::read_dir(dir.path())
            .expect("no cached copies")
            .count(),
        3
    );
}
