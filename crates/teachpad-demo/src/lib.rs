//! A script player and interactive Gemini tutor for TeachPad.
//!
//! Use [`run`] for a live lesson and [`play`] for offline script playback.
//! Only live requests use the provider credentials configured through Runvil.
//!
//! # Examples
//!
//! ```
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), teachpad_demo::ScriptError> {
//! use teachpad_demo::{Pace, Script, play};
//! use teachpad_session::{Session, Version};
//!
//! let script = Script::parse(
//!     r#"[
//!         { "tool": "new_page", "args": { "section_title": "Section title" } },
//!         { "tool": "pop_quiz", "as": "choice", "args": {
//!             "question": "Which option?",
//!             "options": [
//!                 { "text": "First option", "correct": true },
//!                 { "text": "Second option", "correct": false }
//!             ] } },
//!         { "answer": { "quiz": "@choice", "picks": [1] } }
//!     ]"#,
//! )?;
//! let (session, mut events) = Session::new();
//! play(&session, &mut events, &script, Pace::Instant).await?;
//!
//! let changes = session.changes_since(Version::ZERO);
//! let wire = serde_json::to_value(changes.frames()).expect("frames serialize");
//! assert_eq!(wire[0]["page"]["blocks"][0]["options"][1]["state"], "disabled");
//! # Ok(())
//! # }
//! ```

mod error;
mod pace;
mod player;
mod script;
mod stand_in;
mod tutor;
mod wording;

pub use crate::error::ScriptError;
pub use crate::pace::Pace;
pub use crate::player::{play, run};
pub use crate::script::Script;
pub use crate::tutor::{ReviewError, format_review};
