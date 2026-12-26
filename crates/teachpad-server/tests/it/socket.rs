//! The `/ws` socket: frames down, student frames up.

use serde_json::json;
use teachpad_session::{QuizAnswer, StudentEvent};
use tokio_tungstenite::tungstenite;

use crate::common::{Served, connect_from};

#[tokio::test]
#[ignore = "uses the configured Gemini account for a synthetic lesson"]
async fn live_hydrogen_chat() {
    use teachpad_demo::{Pace, Script, run};

    let mut served = Served::start();
    let mut client = served.connect().await;
    let script = Script::parse(
        r#"[
        {"tool":"new_page"},
        {"tool":"exposition","args":{"markdown":"Our example combines two pairs of apples."}},
        {"tool":"continue_button","args":{"label":"Next"}},
        {"wait":"continue"},
        {"tool":"new_page"}
    ]"#,
    )
    .expect("lesson");
    let student = async {
        while client.next_of("page").await["page"]["continue_label"] != "Next" {}
        client.send(&json!({"type":"say","text":"How many apples in the example? Reply with just the digit."})).await;
        loop {
            let chat = client.next_of("chat").await;
            if chat["state"] == "awaiting_input" && chat["entries"][1].is_object() {
                assert_eq!(chat["entries"][1]["kind"], "assistant", "{chat}");
                assert!(
                    chat["entries"][1]["text"]
                        .as_str()
                        .is_some_and(|text| text.contains('4')),
                    "{chat}"
                );
                break;
            }
        }
        client.send(&json!({"type":"continue","page":1})).await;
        while client.next_of("page").await["page"]["number"] != 2 {}
    };
    tokio::select! {
        end = run(&served.session, &mut served.events, &script, Pace::Instant) => panic!("player ended early: {end:?}"),
        () = student => {}
    }
    served.stop().await;
}

fn quiz() -> serde_json::Value {
    json!({ "question": "Which option?", "options": [
        { "text": "First option", "correct": true },
        { "text": "Second option", "correct": false, "feedback": "Try again." },
    ] })
}

#[tokio::test]
async fn a_reconnecting_reader_gets_the_reply_so_far_and_only_one_final_entry() {
    use teachpad_session::ChatState;

    let served = Served::start();
    let mut client = served.connect().await;
    client.next_of("chat").await;
    served.session.set_state(ChatState::Working);
    served.session.append_reply("Two ");
    let mut first = client.next_of("chat").await;
    if first["state"] == "working" {
        first = client.next_of("chat").await;
    }
    assert_eq!(first["preview"], "Two ");
    assert_eq!(first["entries"], json!([]));
    served.session.append_reply("pairs");
    let mut second = served.connect().await;
    let partial = second.next_of("chat").await;
    assert_eq!(partial["state"], "streaming");
    assert_eq!(partial["preview"], "Two pairs");
    served.session.assistant_message("Two pairs make four.");
    served.session.set_state(ChatState::AwaitingInput);
    let complete = second.next_of("chat").await;
    assert!(complete.get("preview").is_none());
    assert_eq!(complete["entries"].as_array().expect("entries").len(), 1);
    assert_eq!(complete["entries"][0]["text"], "Two pairs make four.");
    served.stop().await;
}

#[tokio::test]
async fn a_new_connection_gets_every_page_and_then_the_chat() {
    let served = Served::start();
    for (tool, args) in [
        ("new_page", json!({ "section_title": "Section title" })),
        ("exposition", json!({ "markdown": "An opening paragraph." })),
        ("new_page", json!({ "section_title": "Reading the Result" })),
    ] {
        served
            .session
            .apply(tool, &args)
            .expect("the command applies");
    }
    served.session.assistant_message("Read this section.");

    let mut client = served.connect().await;
    let first = client.next().await;
    let second = client.next().await;
    let chat = client.next().await;

    assert_eq!(first["type"], "page");
    assert_eq!(first["page_count"], 2);
    assert_eq!(first["page"]["number"], 1);
    assert_eq!(first["page"]["blocks"][0]["kind"], "exposition");
    assert_eq!(second["page"]["section_title"], "Reading the Result");
    assert_eq!(chat["type"], "chat");
    assert_eq!(chat["entries"][0]["text"], "Read this section.");
    served.stop().await;
}

#[tokio::test]
async fn a_command_arrives_as_a_page_frame() {
    let served = Served::start();
    let mut client = served.connect().await;
    assert_eq!(client.next().await["type"], "chat");

    served
        .session
        .apply("new_page", &json!({}))
        .expect("the command applies");
    let started = client.next().await;
    served
        .session
        .apply("tip", &json!({ "markdown": "Check your work." }))
        .expect("the command applies");
    let grown = client.next().await;

    assert_eq!(started["type"], "page");
    assert_eq!(started["page"]["blocks"], json!([]));
    assert_eq!(grown["page"]["blocks"][0]["variant"], "tip");
    served.stop().await;
}

#[tokio::test]
async fn an_answer_comes_back_as_page_state_and_reaches_the_host() {
    let mut served = Served::start();
    served
        .session
        .apply("new_page", &json!({}))
        .expect("the command applies");
    served
        .session
        .apply("pop_quiz", &quiz())
        .expect("the command applies");
    let mut client = served.connect().await;
    client.next_of("chat").await;

    client
        .send(&json!({ "type": "answer", "quiz": "b1", "picks": [1] }))
        .await;
    let page = client.next().await;

    assert_eq!(page["type"], "page");
    let block = &page["page"]["blocks"][0];
    assert_eq!(block["options"][1]["state"], "disabled");
    assert_eq!(block["feedback"], json!(["Try again."]));
    let event = served.next_event().await;
    assert!(matches!(
        event,
        StudentEvent::QuizAnswered {
            attempt: 1,
            answer: QuizAnswer::Picks { correct: false, .. },
            ..
        }
    ));
    served.stop().await;
}

#[tokio::test]
async fn two_clients_see_the_same_state() {
    let mut served = Served::start();
    let mut one = served.connect().await;
    let mut two = served.connect().await;
    one.next_of("chat").await;
    two.next_of("chat").await;

    let page = json!({
        "id": "section-2", "number": 2, "title": "Practice",
        "system": "Offer a hint.", "user": "Focus on the first step."
    });
    one.send(&json!({ "type": "say", "text": "Can you explain?", "page": page }))
        .await;
    let seen_by_one = one.next().await;
    let seen_by_two = two.next().await;

    assert_eq!(seen_by_one["entries"][0]["kind"], "user");
    assert_eq!(seen_by_one["entries"][0]["text"], "Can you explain?");
    assert_eq!(seen_by_one, seen_by_two);
    assert!(!seen_by_one.to_string().contains("Offer a hint."));
    assert!(seen_by_one["entries"][0].get("page").is_none());
    assert_eq!(
        served.next_event().await,
        StudentEvent::UserMessage {
            page: Some(serde_json::from_value(page).expect("valid context")),
            text: "Can you explain?".to_owned()
        },
    );
    served.stop().await;
}

#[tokio::test]
async fn a_frame_the_server_cannot_use_is_skipped_and_the_connection_stays_up() {
    let mut served = Served::start();
    let mut client = served.connect().await;
    client.next_of("chat").await;

    client.send_text("this is not JSON").await;
    client
        .send(&json!({ "type": "shout", "text": "Hello." }))
        .await;
    client
        .send(&json!({ "type": "answer", "quiz": "b9", "picks": [0] }))
        .await;
    client
        .send(&json!({ "type": "say", "text": "Still here." }))
        .await;

    // The three frames before it changed nothing, so the next frame is the
    // chat with the one message.
    let chat = client.next().await;
    assert_eq!(chat["type"], "chat");
    assert_eq!(
        chat["entries"].as_array().map(Vec::len),
        Some(1),
        "only the last frame was a student action"
    );
    assert_eq!(chat["entries"][0]["text"], "Still here.");
    assert_eq!(
        served.next_event().await,
        StudentEvent::UserMessage {
            page: None,
            text: "Still here.".to_owned()
        },
    );
    served.stop().await;
}

#[tokio::test]
async fn reconnect_restores_the_transcript_without_repeating_an_action() {
    let mut served = Served::start();
    let mut first = served.connect().await;
    first.next_of("chat").await;
    first.send(&json!({"type":"say", "text":"First"})).await;
    let chat = first.next_of("chat").await;
    drop(first);
    let mut second = served.connect().await;
    assert_eq!(second.next_of("chat").await, chat);
    second.send(&json!({"type":"say", "text":"Second"})).await;
    for text in ["First", "Second"] {
        assert_eq!(
            served.next_event().await,
            StudentEvent::UserMessage {
                page: None,
                text: text.to_owned()
            }
        );
    }
    served.stop().await;
}

#[tokio::test]
async fn an_upgrade_from_a_foreign_origin_is_refused() {
    let served = Served::start();

    connect_from(&served.socket_url(), &served.origin())
        .await
        .expect("a page of this server upgrades");
    let other = Served::start();
    let foreign = connect_from(&served.socket_url(), &other.origin())
        .await
        .expect_err("a different loopback server is a different origin");
    assert!(matches!(foreign, tungstenite::Error::Http(reply) if reply.status() == 403));
    other.stop().await;
    let refused = connect_from(&served.socket_url(), "https://evil.example")
        .await
        .expect_err("a foreign page is refused");

    match refused {
        tungstenite::Error::Http(response) => {
            assert_eq!(response.status(), tungstenite::http::StatusCode::FORBIDDEN);
        }
        other => panic!("expected an HTTP 403, got {other:?}"),
    }
    served.stop().await;
}
