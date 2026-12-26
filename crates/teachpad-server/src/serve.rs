//! Opening the listener and serving on it.
//!
//! Both are plain functions. [`bind`] returns the listener before any task
//! runs, so the caller knows the address first. [`serve`] is one future for
//! the caller to run on its own runtime, and it stops on the caller's
//! signal.

use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use teachpad_demo::Script;
use teachpad_session::Session;
use tokio::sync::{mpsc, watch};

use crate::app::{AppState, router};
use crate::assets::UiSource;
use crate::error::BindError;

/// How a server is set up.
///
/// # Examples
///
/// ```
/// use teachpad_server::Options;
///
/// // The UI files built with the server.
/// let built = Options::new();
/// // The files `npm run watch` keeps current, for the styling loop.
/// let from_disk = Options::new().with_ui_folder("ui/dist");
/// # let _ = (built, from_disk);
/// ```
#[derive(Debug, Clone, Default)]
pub struct Options {
    review_folder: Option<PathBuf>,
    ui_folder: Option<PathBuf>,
    lesson: Option<crate::LessonPack>,
    library: bool,
    library_folder: Option<PathBuf>,
}

impl Options {
    /// Enable expert review for a library or a single packed website. Notes are
    /// saved under the user's documents folder, with a home directory fallback.
    ///
    /// # Errors
    ///
    /// Returns an error for a script or when no user directory is available.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use teachpad_server::Options;
    /// let options = Options::new().with_library().with_review()?;
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn with_review(mut self) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.library || self.lesson.is_some(),
            "review requires a library or a .teachpad website"
        );
        let documents = dirs::document_dir()
            .or_else(dirs::home_dir)
            .context("cannot locate a folder for review notes")?;
        self.review_folder = Some(documents.join("TeachPad Reviews"));
        Ok(self)
    }

    /// Open the library by default, or preview a local pack or JSON script.
    /// Run the returned script with the root session only when one is present.
    ///
    /// # Errors
    ///
    /// Returns an error identifying an unreadable or invalid local file.
    ///
    /// # Examples
    ///
    /// ```
    /// use teachpad_server::Options;
    /// let (options, script) = Options::from_path(None)?;
    /// assert!(script.is_none());
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn from_path(path: Option<&Path>) -> anyhow::Result<(Self, Option<Script>)> {
        let Some(path) = path else {
            return Ok((Self::new().with_library(), None));
        };
        if path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("teachpad") || ext.eq_ignore_ascii_case("zip")
        }) {
            let lesson = crate::LessonPack::open(path)
                .with_context(|| format!("open lesson {}", path.display()))?;
            let companion = Script::companion(lesson.title(), lesson.tutor_notes());
            return Ok((Self::new().with_lesson(lesson), Some(companion)));
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read the script {}", path.display()))?;
        let script =
            Script::parse(&text).with_context(|| format!("parse the script {}", path.display()))?;
        Ok((Self::new(), Some(script)))
    }

    /// Start at the public lesson library. The host needs no startup script.
    ///
    /// ```
    /// use teachpad_server::Options;
    /// let options = Options::new().with_library();
    /// ```
    #[must_use]
    pub fn with_library(mut self) -> Self {
        self.library = true;
        self.library_folder = None;
        self.lesson = None;
        self
    }

    /// Open a built catalog from disk without contacting GitHub.
    /// The library reads the manifest and its assets when it synchronizes.
    ///
    /// # Errors
    ///
    /// Returns an error if the folder contains no regular `manifest.json` file.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use teachpad_server::Options;
    /// let options = Options::new().with_local_library("../teachpad-lessons/dist")?;
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn with_local_library(self, folder: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let folder = folder.into();
        let manifest = folder.join("manifest.json");
        anyhow::ensure!(
            !folder.as_os_str().is_empty() && manifest.is_file(),
            "expected a catalog file at {}",
            manifest.display()
        );
        let mut options = self.with_library();
        options.library_folder = Some(folder);
        Ok(options)
    }

    /// Show a packed website in the lesson pane alongside the tutor.
    ///
    /// ```no_run
    /// use teachpad_server::{LessonPack, Options};
    /// let options = Options::new().with_lesson(LessonPack::open("preview.teachpad")?);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    #[must_use]
    pub fn with_lesson(mut self, lesson: crate::LessonPack) -> Self {
        self.library = false;
        self.library_folder = None;
        self.lesson = Some(lesson);
        self
    }

    /// Returns the default setup: the UI files built with the server.
    ///
    /// # Examples
    ///
    /// ```
    /// use teachpad_server::Options;
    ///
    /// let options = Options::new();
    /// assert!(options.ui_folder().is_none());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Serves the UI files, including the microphone worklet, from a folder on disk in
    /// place of the built ones. The files are read on every request, so a
    /// rebuilt bundle shows on refresh.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::Path;
    ///
    /// use teachpad_server::Options;
    ///
    /// let options = Options::new().with_ui_folder("ui/dist");
    /// assert_eq!(options.ui_folder(), Some(Path::new("ui/dist")));
    /// ```
    #[must_use]
    pub fn with_ui_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.ui_folder = Some(folder.into());
        self
    }

    /// Returns the folder the UI files are read from, when one is set.
    ///
    /// # Examples
    ///
    /// ```
    /// use teachpad_server::Options;
    ///
    /// assert!(Options::new().ui_folder().is_none());
    /// ```
    #[must_use]
    pub fn ui_folder(&self) -> Option<&Path> {
        self.ui_folder.as_deref()
    }
}

/// Opens a listener on `127.0.0.1`, on the given port or on one the
/// operating system picks.
///
/// The listener is open when this returns, so its address is the app's
/// address before any task runs.
///
/// # Errors
///
/// Returns a [`BindError`] when the address cannot be opened, for example
/// because another program holds the port.
///
/// # Examples
///
/// ```
/// use teachpad_server::bind;
///
/// let listener = bind(None)?;
/// let address = listener.local_addr().expect("the listener has an address");
/// assert!(address.ip().is_loopback());
/// println!("http://{address}");
/// # Ok::<(), teachpad_server::BindError>(())
/// ```
pub fn bind(port: Option<u16>) -> Result<TcpListener, BindError> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port.unwrap_or(0)));
    TcpListener::bind(address).map_err(|source| BindError { address, source })
}

/// Serves the UI and its socket on a listener until `shutdown` resolves.
///
/// This spawns one task for each connection on the caller's runtime, and
/// each socket task watches the same signal and closes its socket. The
/// future ends once `shutdown` has resolved and every connection is
/// closed. A caller that wants a bound on that wait puts a timeout around
/// the future and drops it.
///
/// # Errors
///
/// Returns the `std::io::Error` of a listener that the runtime cannot take
/// over.
///
/// # Examples
///
/// ```no_run
/// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
/// use teachpad_server::{Options, bind, serve};
/// use teachpad_session::Session;
///
/// let (session, _events) = Session::new();
/// let listener = bind(None)?;
/// println!("http://{}", listener.local_addr()?);
/// let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
/// let shutdown = async move {
///     // A dropped sender stops the server too.
///     let _ = stopped.await;
/// };
/// serve(listener, session, Options::new(), shutdown).await?;
/// # drop(stop);
/// # Ok(())
/// # }
/// ```
pub async fn serve<F>(
    listener: TcpListener,
    session: Session,
    options: Options,
    shutdown: F,
) -> std::io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let (stop, stopping) = watch::channel(false);
    let stop = Arc::new(stop);
    let (open, mut closed) = mpsc::channel::<()>(1);
    let ui = options.ui_folder.map_or(UiSource::Embedded, |folder| {
        UiSource::Folder(Arc::from(folder))
    });
    let speech = crate::speech::Service::default();
    let app = router(AppState {
        review_folder: options.review_folder.map(Arc::from),
        home: options.library,
        library_folder: options.library_folder.map(Arc::from),
        lesson: options.lesson,
        speech: speech.clone(),
        session,
        ui,
        stopping,
        open,
    });

    let signal = {
        let stop = Arc::clone(&stop);
        async move {
            shutdown.await;
            stop.send_replace(true);
        }
    };
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(signal)
        .await;
    // On an early end the sockets are told here.
    stop.send_replace(true);
    // The router is gone by now, so the socket tasks hold the only senders
    // left, and the channel closes when the last of them ends.
    let _ = closed.recv().await;
    speech.shutdown().await;
    served
}

#[cfg(test)]
mod tests {
    use super::Options;

    #[test]
    fn local_library_requires_a_manifest_file_before_serving() {
        let folder = tempfile::tempdir().expect("create catalog folder");
        let manifest = folder.path().join("manifest.json");
        let error = Options::new()
            .with_local_library(folder.path())
            .expect_err("missing catalog");
        assert!(error.to_string().contains(&manifest.display().to_string()));
        std::fs::create_dir(&manifest).expect("create a directory with the manifest name");
        assert!(Options::new().with_local_library(folder.path()).is_err());
    }

    #[test]
    fn choosing_the_public_library_clears_the_local_override() {
        let folder = tempfile::tempdir().expect("create catalog folder");
        std::fs::write(folder.path().join("manifest.json"), r#"{"lessons":[]}"#)
            .expect("write catalog");
        let local = Options::new()
            .with_local_library(folder.path())
            .expect("local library");
        assert!(local.library);
        assert_eq!(local.library_folder.as_deref(), Some(folder.path()));
        let public = local.with_library();
        assert!(public.library);
        assert!(public.library_folder.is_none());
    }
}
