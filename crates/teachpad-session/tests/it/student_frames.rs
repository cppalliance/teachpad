//! The frames the UI sends for the student, read from the fixture that the
//! UI tests read too.

use std::collections::BTreeMap;

use serde_json::json;
use teachpad_session::{StudentFrame, Version};

use crate::common::{apply_all, read, session};

const STUDENT_FRAMES: &str = include_str!("../../fixtures/student-frames.json");

#[tokio::test]
async fn a_session_takes_every_frame_in_the_fixture() {
    let mut examples: BTreeMap<String, StudentFrame> =
        serde_json::from_str(STUDENT_FRAMES).expect("every example parses");

    // A lesson that fits the fixture: a pop quiz `b1`, a select-all quiz
    // `b2`, a short-answer quiz `b3`, a Continue button and one reply.
    let (session, mut events) = session();
    apply_all(
        &session,
        &[
            ("new_page", json!({})),
            (
                "pop_quiz",
                json!({ "question": "Which option?", "options": [
                    { "text": "First option", "correct": true },
                    { "text": "Second option", "correct": false },
                ] }),
            ),
            (
                "pop_quiz",
                json!({ "question": "Which options apply?", "multiple": true,
                        "options": [
                    { "text": "First", "correct": true },
                    { "text": "Middle", "correct": false },
                    { "text": "Third", "correct": true },
                ] }),
            ),
            (
                "short_answer",
                json!({ "question": "What does `x` represent?" }),
            ),
            ("continue_button", json!({ "label": "Continue to 3.3" })),
        ],
    );
    session.assistant_message("Read this section, then try the quiz.");

    let order = [
        "say",
        "answer_picks",
        "answer_select",
        "answer_text",
        "continue",
        "regenerate",
        "say_on_page",
        "regenerate_on_page",
    ];
    let mut heard = Vec::new();
    for name in order {
        let frame = examples
            .remove(name)
            .unwrap_or_else(|| panic!("the fixture holds `{name}`"));
        session
            .submit(frame)
            .await
            .unwrap_or_else(|error| panic!("`{name}` is taken: {error}"));
        let event = events.recv().await.expect("an event for each frame");
        heard.push(event.to_model_text());
    }
    assert!(
        examples.is_empty(),
        "the fixture holds examples this test leaves out: {:?}",
        examples.keys()
    );

    assert_eq!(
        heard,
        [
            "Can you explain?",
            "Quiz b1, attempt 1: chose B \"Second option\". Incorrect.",
            "Quiz b2, attempt 1: chose A \"First\" and C \"Third\". Correct.",
            "Quiz b3 (short answer), attempt 1: the student wrote \"My answer.\"",
            "The student pressed \"Continue to 3.3\" on page 1.",
            "The student asked for the last reply again.",
            "Help?",
            "The student asked for the last reply again.",
        ],
    );
    let (frames, _) = read(&session, Version::ZERO);
    let page = &frames[0]["page"];
    assert_eq!(page["blocks"][0]["options"][1]["state"], json!("disabled"));
    assert_eq!(page["blocks"][1]["status"], json!("solved"));
    assert_eq!(page["blocks"][2]["status"], json!("submitted"));
    assert_eq!(page["continue_pressed"], json!(true));
    assert_eq!(
        frames[1]["entries"][1],
        json!({ "kind": "user", "text": "Can you explain?", "at": crate::common::NOW_MS }),
    );
}
