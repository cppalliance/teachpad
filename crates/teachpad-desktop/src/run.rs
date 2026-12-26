//! Starting and stopping the app: the session, the server, the demo and
//! the window.

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Context as _;
use tauri::async_runtime::JoinHandle;
use tauri::webview::NewWindowResponse;
use tauri::{WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt as _;
use teachpad_demo::{Pace, Script};
use teachpad_server::{Options, bind, serve};
use teachpad_session::Session;
use tokio::sync::oneshot;

use crate::navigation::{Navigation, classify_navigation};

/// How long a stop waits for the server to close its sockets. Past it the
/// app exits anyway, so closing the window always finishes.
const STOP_GRACE: Duration = Duration::from_secs(3);

/// Runs the desktop app and returns its exit code.
///
/// The app opens the public library by default. Pass a pack or script to
/// open one file, or `--lessons <folder>` to preview a built catalog.
/// Add `--review` to annotate a packed website and bypass its learning gates.
/// It prints the address it serves on. Everything that
/// can fail on bad input runs before the window opens, and a failure is
/// printed with its chain of causes.
///
/// # Examples
///
/// ```no_run
/// fn main() -> std::process::ExitCode {
///     teachpad_desktop::run()
/// }
/// ```
#[must_use]
pub fn run() -> ExitCode {
    match start() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn startup(args: &[OsString]) -> anyhow::Result<(Options, Option<Script>)> {
    let mut source = args.to_vec();
    let review = source.iter().position(|arg| arg == "--review");
    if let Some(index) = review {
        source.remove(index);
    }
    let (options, script) = match source.as_slice() {
        [] => Options::from_path(None),
        [flag, folder] if flag == "--lessons" => {
            Ok((Options::new().with_local_library(folder)?, None))
        }
        [file] if file != "--lessons" && file != "--review" => {
            Options::from_path(Some(Path::new(file)))
        }
        _ => anyhow::bail!("usage: teachpad [--review] [--lessons <folder> | <file>]"),
    }?;
    Ok((
        if review.is_some() {
            options.with_review()?
        } else {
            options
        },
        script,
    ))
}

#[expect(
    clippy::disallowed_methods,
    reason = "this binary entry point installs the one log subscriber of the process"
)]
fn start() -> anyhow::Result<ExitCode> {
    let subscriber = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .finish();
    tracing::subscriber::set_global_default(subscriber).context("install the log subscriber")?;

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (options, script) = startup(&args)?;
    let listener = bind(None)?;
    let address = listener
        .local_addr()
        .context("read the address of the listener")?;
    let url = url::Url::parse(&format!("http://{address}/")).context("build the app's address")?;
    println!("{url}");

    // The server and the demo run as tasks on Tauri's async runtime, the
    // one runtime of this process.
    let (session, mut events) = Session::new();
    let (stop, stopped) = oneshot::channel::<()>();
    let shutdown = async move {
        // A dropped sender stops the server too.
        let _ = stopped.await;
    };
    let server = tauri::async_runtime::spawn(serve(listener, session.clone(), options, shutdown));
    let demo = script.map(|script| {
        tauri::async_runtime::spawn(async move {
            let played = teachpad_demo::run(&session, &mut events, &script, Pace::Live).await;
            if let Err(error) = played {
                let chain = format!("{:#}", anyhow::Error::new(error));
                tracing::error!(error = %chain, "the script stopped");
            }
        })
    });

    let app = tauri::Builder::default()
        .plugin(
            // The page has no access to Tauri, so the plugin's own click
            // script could only swallow a link. Links are handled in Rust.
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(move |app| {
            // An error returned from here panics inside Tauri and loses
            // its chain, so it is printed here and the app exits.
            if let Err(error) = open_window(app, &url) {
                let error = anyhow::Error::new(error).context("open the window");
                eprintln!("error: {error:#}");
                app.handle().exit(1);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("build the desktop application")?;
    let code = app.run_return(|_app, _event| {});

    if let Some(task) = demo {
        task.abort();
    }
    tauri::async_runtime::block_on(stop_server(stop, server));
    Ok(u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from))
}

/// Opens the one window of the app on the server's address.
fn open_window(app: &mut tauri::App, url: &url::Url) -> tauri::Result<()> {
    let for_links = app.handle().clone();
    let for_new_windows = app.handle().clone();
    let link_origin = url.origin();
    let new_window_origin = url.origin();
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
        .title("TeachPad")
        .inner_size(1280.0, 800.0)
        .min_inner_size(720.0, 480.0)
        .on_navigation(
            move |target| match classify_navigation(&link_origin, target.as_str()) {
                Navigation::Allow => true,
                Navigation::OpenExternally => {
                    open_outside(&for_links, target.as_str());
                    false
                }
            },
        )
        // A link that asks for a new window never gets one inside the app.
        .on_new_window(move |target, _features| {
            if classify_navigation(&new_window_origin, target.as_str())
                == Navigation::OpenExternally
            {
                open_outside(&for_new_windows, target.as_str());
            }
            NewWindowResponse::Deny
        })
        .build()?;
    #[cfg(target_os = "linux")]
    if let Err(error) = enable_microphone(&window, url.origin()) {
        tracing::warn!(%error, "could not enable microphone access");
    }
    drop(window);
    Ok(())
}

// WebKitGTK denies media requests by default. Only the local app may
// request audio. Do not grant camera access or arbitrary permissions.
#[cfg(target_os = "linux")]
fn enable_microphone(window: &tauri::WebviewWindow, origin: url::Origin) -> tauri::Result<()> {
    use webkit2gtk::{
        PermissionRequestExt as _, SettingsExt as _, UserMediaPermissionRequest,
        UserMediaPermissionRequestExt as _, WebViewExt as _, glib::Cast as _,
    };

    window.with_webview(move |webview| {
        let view = webview.inner();
        if let Some(settings) = view.settings() {
            settings.set_enable_media_stream(true);
        }
        view.connect_permission_request(move |view, request| {
            let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() else {
                return false;
            };
            if view.uri().is_some_and(|uri| {
                crate::navigation::allow_microphone(
                    &origin,
                    &uri,
                    media.is_for_audio_device(),
                    media.is_for_video_device(),
                )
            }) {
                request.allow();
            } else {
                request.deny();
            }
            true
        });
    })
}

/// Opens an address in the system browser.
fn open_outside(app: &tauri::AppHandle, target: &str) {
    if let Err(error) = app.opener().open_url(target, None::<&str>) {
        tracing::warn!(%error, target, "a link could not be opened in the system browser");
    }
}

/// Signals the server to stop and waits for it, for the grace window at
/// most.
async fn stop_server(stop: oneshot::Sender<()>, server: JoinHandle<std::io::Result<()>>) {
    // The receiver lives in the server task. If that task is gone, the
    // wait below ends at once.
    let _ = stop.send(());
    match tokio::time::timeout(STOP_GRACE, server).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(error))) => tracing::error!(%error, "the server ended with an error"),
        Ok(Err(error)) => tracing::error!(%error, "the server task failed"),
        Err(_) => {
            tracing::warn!("the server was still closing its sockets when the grace window ended");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_opens_the_library_without_a_script() {
        assert!(startup(&[]).expect("open library").1.is_none());
    }

    #[test]
    fn review_is_opt_in_for_websites() {
        let flag = OsString::from("--review");
        assert!(
            startup(std::slice::from_ref(&flag))
                .expect("open review library")
                .1
                .is_none()
        );
        assert!(startup(&[flag.clone(), flag.clone()]).is_err());
        let folder = tempfile::tempdir().expect("temp dir");
        let script = folder.path().join("preview.json");
        std::fs::write(&script, r#"[{"tool":"new_page"}]"#).expect("script");
        assert!(startup(&[flag, script.into_os_string()]).is_err());
    }

    #[test]
    fn a_local_catalog_opens_without_a_startup_script() {
        let folder = tempfile::tempdir().expect("create catalog folder");
        std::fs::write(folder.path().join("manifest.json"), r#"{"lessons":[]}"#)
            .expect("write catalog");
        let args = [
            OsString::from("--lessons"),
            folder.path().to_owned().into_os_string(),
        ];
        assert!(startup(&args).expect("open local catalog").1.is_none());
    }

    #[test]
    fn the_library_switch_requires_one_folder_and_excludes_a_file() {
        for args in [
            vec!["--lessons"],
            vec!["--lessons", "dist", "one.teachpad"],
            vec!["one.teachpad", "--lessons", "dist"],
        ] {
            let args: Vec<_> = args.into_iter().map(OsString::from).collect();
            let error = startup(&args).expect_err("invalid launch arguments");
            assert!(error.to_string().contains("usage: teachpad"));
        }
    }

    #[test]
    fn a_script_that_cannot_be_read_is_reported_with_its_path_and_cause() {
        let folder = tempfile::TempDir::new().expect("a temp folder");
        let missing = folder.path().join("missing.json");
        let error = Options::from_path(Some(&missing)).expect_err("the file is missing");
        let chain = format!("{error:#}");
        assert!(chain.starts_with(&format!("read the script {}: ", missing.display())));

        let broken = folder.path().join("broken.json");
        std::fs::write(
            &broken,
            r#"[{ "tool": "new_page" }, { "shout": "Hello." }]"#,
        )
        .expect("the script is written");
        let error = Options::from_path(Some(&broken)).expect_err("the second step is no step");
        let chain = format!("{error:#}");
        assert!(chain.starts_with(&format!(
            "parse the script {}: step 2 is not a step: ",
            broken.display()
        )));
    }

    #[test]
    fn a_script_on_disk_is_read() {
        let folder = tempfile::TempDir::new().expect("a temp folder");
        let path = folder.path().join("one-page.json");
        std::fs::write(&path, r#"[{ "tool": "new_page" }]"#).expect("the script is written");
        assert!(
            startup(&[path.into_os_string()])
                .expect("the script parses")
                .1
                .is_some()
        );
    }
}
