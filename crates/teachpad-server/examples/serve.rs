//! Serves the lesson library or a local preview for a browser.
//!
//! ```text
//! cargo run -p teachpad-server --example serve -- [--review] [--lessons <folder> | --script <file>] [--fast] [--port <number>] [--ui <folder>]
//! ```
//!
//! It prints the address to open. `--lessons` uses a built catalog on disk.
//! `--script` opens a single script or pack. `--fast` skips script pacing for
//! screenshots. `--port` asks for a fixed port. `--ui` serves the UI files
//! from a folder such as `ui/dist`, which `npm run watch` keeps current, so
//! a style edit shows on refresh. Ctrl+C stops it.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, bail};
use teachpad_demo::{Pace, run};
use teachpad_server::{Options, bind, serve};
use teachpad_session::Session;

const USAGE: &str = "usage: serve [--review] [--lessons <folder> | --script <file>] [--fast] [--port <number>] [--ui <folder>]";

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// What the command line asks for.
#[derive(Debug, Default)]
struct Args {
    script: Option<PathBuf>,
    lessons: Option<PathBuf>,
    review: bool,
    fast: bool,
    port: Option<u16>,
    ui: Option<PathBuf>,
}

impl Args {
    fn parse(mut words: impl Iterator<Item = String>) -> anyhow::Result<Self> {
        let mut args = Self::default();
        while let Some(word) = words.next() {
            let mut value = || {
                words
                    .next()
                    .with_context(|| format!("{word} needs a value. {USAGE}"))
            };
            match word.as_str() {
                "--script" | "--lessons" => {
                    if args.script.is_some() || args.lessons.is_some() {
                        bail!("choose one lesson source. {USAGE}");
                    }
                    let path = value()?;
                    if path.starts_with("--") || path.is_empty() {
                        bail!("{word} needs a path. {USAGE}");
                    }
                    if word == "--script" {
                        args.script = Some(path.into());
                    } else {
                        args.lessons = Some(path.into());
                    }
                }
                "--fast" => args.fast = true,
                "--review" if !args.review => args.review = true,
                "--port" => {
                    let port = value()?;
                    let number = port
                        .parse()
                        .with_context(|| format!("`{port}` is not a port number"))?;
                    args.port = Some(number);
                }
                "--ui" => args.ui = Some(PathBuf::from(value()?)),
                other => bail!("unknown argument `{other}`. {USAGE}"),
            }
        }
        Ok(args)
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "this binary entry point installs the one log subscriber of the process"
)]
fn start() -> anyhow::Result<()> {
    let args = Args::parse(std::env::args().skip(1))?;
    let subscriber = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .finish();
    tracing::subscriber::set_global_default(subscriber).context("install the log subscriber")?;

    // Everything that can fail on bad input runs before the server starts.
    let (mut options, script) = match args.lessons {
        Some(folder) => (Options::new().with_local_library(folder)?, None),
        None => Options::from_path(args.script.as_deref())?,
    };
    if args.review {
        options = options.with_review()?;
    }
    let listener = bind(args.port)?;
    let address = listener
        .local_addr()
        .context("read the address of the listener")?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("start the async runtime")?;
    runtime.block_on(async {
        let (session, mut events) = Session::new();
        if let Some(folder) = args.ui {
            options = options.with_ui_folder(folder);
        }
        let pace = if args.fast { Pace::Instant } else { Pace::Live };
        println!("http://{address}");

        let app = serve(listener, session.clone(), options, ctrl_c());
        let Some(script) = script else {
            return app.await.context("serve the app");
        };
        let demo = run(&session, &mut events, &script, pace);
        tokio::select! {
            ended = app => ended.context("serve the app"),
            played = demo => played.context("play the script"),
        }
    })
}

/// Resolves when the user presses Ctrl+C. If the handler cannot be
/// installed, the server runs until the process is killed.
async fn ctrl_c() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "Ctrl+C cannot be watched, so only a kill stops this server");
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_catalog_can_be_combined_with_ui_and_port() {
        let args = Args::parse(
            [
                "--port",
                "8123",
                "--review",
                "--lessons",
                "built catalog",
                "--ui",
                "ui/dist",
            ]
            .into_iter()
            .map(String::from),
        )
        .expect("local library arguments");
        assert_eq!(args.lessons, Some(PathBuf::from("built catalog")));
        assert_eq!(args.port, Some(8123));
        assert!(args.review);
        assert_eq!(args.ui, Some(PathBuf::from("ui/dist")));
        assert!(args.script.is_none());
    }

    #[test]
    fn missing_or_conflicting_sources_are_rejected() {
        for args in [
            vec!["--review", "--review"],
            vec!["--lessons"],
            vec!["--lessons", "--fast"],
            vec!["--lessons", "dist", "--script", "one.json"],
            vec!["--script", "one.json", "--lessons", "dist"],
            vec!["--lessons", "one", "--lessons", "two"],
        ] {
            assert!(Args::parse(args.into_iter().map(String::from)).is_err());
        }
    }
}
