//! Session frames produced through the public player API.

use serde_json::json;
use teachpad_demo::{Pace, Script, play};
use teachpad_session::{Session, Version};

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
