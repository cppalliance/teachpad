use std::fs;

use axum::body::Body;
use axum::http::{Request, header};
use axum::response::Response;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::*;
use crate::app::{
    self,
    testing::{body_json, body_text},
};
use crate::library::tests::state;
use crate::{LessonPack, pack};

fn lesson(id: &str) -> LessonPack {
    LessonPack::read(pack::tests::named_archive(
        id,
        "web/index.html",
        "web/image.png",
    ))
    .expect("preview")
}

fn submission() -> Value {
    json!({
        "id":"turn-1",
        "page":{"id":"intro","number":1,"title":"Introduction","system":"Private guidance","user":"Private prefix"},
        "text":"Change the caption."
    })
}

async fn request(router: &Router, endpoint: &str, body: Option<Value>) -> Response {
    let request = match body {
        Some(json) => Request::post(endpoint)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string())),
        None => Request::get(endpoint).body(Body::empty()),
    }
    .expect("request");
    router.clone().oneshot(request).await.expect("response")
}

#[tokio::test]
async fn only_a_reviewer_can_record_and_retries_cannot_duplicate_or_replace_a_note() {
    let mut player = state();
    player.home = false;
    player.lesson = Some(lesson("lesson"));
    let student = app::router(player.clone());
    let endpoint = "/review/notes";
    let note = submission();
    assert_eq!(
        request(&student, endpoint, Some(note.clone()))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request(&student, "/review/save", Some(json!({})))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(
        !body_text(request(&student, "/", None).await)
            .await
            .contains("teachpad-review")
    );

    let dir = tempfile::tempdir().expect("review directory");
    player.review_folder = Some(dir.path().into());
    let reviewer = app::router(player);
    for path in ["/", "/home"] {
        assert!(
            body_text(request(&reviewer, path, None).await)
                .await
                .contains("teachpad-review")
        );
    }
    let foreign = Request::post(endpoint)
        .header(header::ORIGIN, "https://example.org")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(note.to_string()))
        .expect("request");
    assert_eq!(
        reviewer
            .clone()
            .oneshot(foreign)
            .await
            .expect("response")
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&reviewer, "/review/save", Some(json!({})))
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let receipt = body_json(request(&reviewer, endpoint, Some(note.clone())).await).await;
    assert_eq!(receipt["count"], 1);
    let path = receipt["path"].as_str().expect("path");
    let written = fs::read_to_string(path).expect("autosaved");
    assert!(written.contains("## Page 1 · Introduction"));
    assert!(written.contains("Change the caption."));
    assert!(!written.contains("Private"));
    assert_eq!(
        body_json(request(&reviewer, endpoint, Some(note.clone())).await).await,
        receipt
    );
    let mut conflict = note;
    conflict["text"] = json!("A different note.");
    assert_eq!(
        request(&reviewer, endpoint, Some(conflict)).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        body_json(request(&reviewer, endpoint, None).await).await,
        receipt
    );
    assert_eq!(fs::read_to_string(path).expect("still intact"), written);
}

fn note(id: &str, number: u32, text: &str) -> Note {
    Note {
        id: id.to_owned(),
        number,
        page: format!("p{number}"),
        title: format!("Section {number}"),
        text: text.to_owned(),
    }
}

#[tokio::test]
async fn organize_only_annotated_pages_in_reading_order_and_recover_the_originals() {
    let dir = tempfile::tempdir().expect("folder");
    let book = Notebook::new(dir.path(), &lesson("one"));
    book.record(note("a", 9, "A")).await.expect("first");
    book.record(note("b", 2, "B")).await.expect("second");
    let receipt = book.record(note("c", 9, "C")).await.expect("third");
    let book = Notebook::new(dir.path(), &lesson("one"));
    assert_eq!(book.status().await.expect("reopen").count, 3);
    let other = Notebook::new(dir.path(), &lesson("two"));
    assert_eq!(other.status().await.expect("separate lesson").count, 0);
    let snapshot = book.snapshot().await.expect("snapshot");
    let pages: Value = serde_json::from_str(snapshot.input()).expect("model input");
    assert_eq!(
        pages,
        json!([
            {"heading":"## Page 2 · Section 2","notes":["B"]},
            {"heading":"## Page 9 · Section 9","notes":["A","C"]}
        ])
    );
    let original = fs::read_to_string(&receipt.path).expect("notes");
    assert!(original.find("## Page 2").expect("two") < original.find("## Page 9").expect("nine"));
    let partial = Some("## Page 2 · Section 2\n\nOnly one.".to_owned());
    let fallback = book
        .finish(snapshot, partial)
        .await
        .expect("incomplete response");
    assert!(!fallback.formatted);
    assert_eq!(fallback.markdown, original);
    let draft = "## Page 2 · Section 2\n\nB\n\n## Page 9 · Section 9\n\n- A\n- C";
    let result = book
        .finish(
            book.snapshot().await.expect("all pages"),
            Some(draft.into()),
        )
        .await
        .expect("save");
    assert!(result.formatted);
    assert_eq!(
        result.markdown,
        fs::read_to_string(&receipt.path).expect("review")
    );
    assert_eq!(result.markdown, format!("# Preview — Review\n\n{draft}\n"));
    let again = book.snapshot().await.expect("notes are still available");
    assert_eq!(
        serde_json::from_str::<Value>(again.input()).expect("json"),
        pages
    );
    book.record(note("d", 10, "D"))
        .await
        .expect("while generating");
    assert!(matches!(
        book.finish(again, Some(draft.into())).await,
        Err(StatusCode::CONFLICT)
    ));
    let raw = book
        .finish(book.snapshot().await.expect("snapshot"), None)
        .await
        .expect("model unavailable");
    assert!(!raw.formatted);
    assert!(raw.markdown.contains("- D"));
}

#[tokio::test]
async fn a_write_failure_is_safe_to_retry_across_two_windows() {
    let dir = tempfile::tempdir().expect("folder");
    let first = Notebook::new(dir.path(), &lesson("one"));
    let second = first.clone();
    let path = first.status().await.expect("location").path;
    fs::create_dir(&path).expect("simulate unwritable report");
    assert!(first.record(note("1", 1, "Hello")).await.is_err());
    fs::remove_dir(&path).expect("unblock writing");
    let (retry, concurrent) = tokio::join!(
        first.record(note("1", 1, "Hello")),
        second.record(note("2", 2, "World"))
    );
    retry.expect("retry");
    concurrent.expect("other tab");
    assert_eq!(first.status().await.expect("count").count, 2);
    let markdown = fs::read_to_string(path).expect("restored document");
    assert_eq!(markdown.matches("Hello").count(), 1);
    assert!(markdown.contains("World"));
}
