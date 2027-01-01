# Architecture

## Bird's eye view

Launch TeachPad without a file to browse the [lesson catalog](https://github.com/cppalliance/teachpad-lessons). Home synchronizes the library at startup. **Start lesson** opens a verified pack on disk. A developer can pass a single archive or JSON script, or use `--lessons <folder>` to browse an entire local build.

## Library synchronization

Home and **Refresh** request `GET /api/catalog`. The server checks the public GitHub release and synchronizes all listed lesson archives and covers. Each listing includes a UTC `updatedAt` timestamp, the archive size, SHA-1 and SHA-256 values and the cover digest. The server uses the publication metadata and checksums to reuse unchanged files and verify updates. The verified library persists between launches. If synchronization fails, Home indicates offline operation when a saved library is available. Without a usable library the student can retry.

For local development, `Options::new().with_local_library(folder)?` checks for `manifest.json` before the server binds its listener. This selects the library view and supplies the catalog folder to the server. The server reads the manifest and its assets from that folder without checking GitHub. Both launchers reject a simultaneous file preview.

## Lesson sessions

A packed lesson runs its website in a sandboxed frame. The website owns activities, answers and progression. A message port lets it publish the student's place, navigation state and checkpoint, and receive Previous and Next actions. The host draws the shared controls and chat. The Rust tutor starts with the title and notes supplied by the pack.

A JSON script uses the textbook renderer. Each command changes the session, which sends page and chat frames to the UI. A scripted quiz can use session grading. Both modes use the same tutor harness and student events.

## Code map

- `crates/teachpad-session/` - the lesson model, the quiz rules, the chat transcript, the wire frames and the `Session` handle. It is the one crate a host depends on, and it stays free of Axum and Tauri.
  - `src/lesson.rs` holds the `Lesson`, its fold `Lesson::apply`, and the calls a student's actions go through. Its children are plain data and logic: `command.rs` (one argument struct per page command), `block.rs` (the blocks those arguments become), `quiz.rs` (quiz blocks and the part of them the UI receives), `quiz_rules.rs` (the quiz rules, as plain functions), `page.rs`, `id.rs` and `refusal.rs` (why a command or an action is refused).
  - `src/session.rs` holds the `Session` handle: one lock around the lesson and the chat, a version that rises with every change, and `changes_since`, which returns the pages and the chat changed since a reader's cursor. A student action first waits for room on the event channel and then takes the lock, so events reach the host in the order of the changes they report.
  - `src/chat.rs` holds the chat transcript, `src/frames.rs` the frames on the wire both ways, `src/changes.rs` the `Version` and what a reader gets back, and `src/error.rs` the two error types.
  - `src/event.rs` holds the events a host hears about the student.
  - `src/wording.rs` writes everything a model reads: receipts, refusals, and the line that reports each student event.
  - `fixtures/student-frames.json` holds one example of each frame the UI sends. The Rust tests and the UI tests both read it.
- `crates/teachpad-demo/` - the lesson host shared by the desktop and browser applications.
  - `src/script.rs` reads a script, a JSON list of steps, and checks each step's shape and names up front.
  - `src/player.rs` routes live events to a single tutor throughout `run`, including waits for Continue. Scripted actions stay local. Offline `play` uses deterministic replies from `src/stand_in.rs` and returns at the end of the script.
  - `src/tutor.rs` connects to the local `runvil serve` daemon (via `runvil_host::daemon::ensure_running`) or `RUNVIL_GATEWAY_URL` on demand and routes Gemini 4 Hydrogen requests through `runvil_host::client::GatewayBroker`. It owns the timeout, chat busy state and pending grading retries.
  - `src/tutor/turn.rs` uses `runvil-context` for conversation history and tool exchanges, and `runvil-types` for tool definitions, stream events and errors. Each turn starts with the latest page and chat from the student view. Gemini can read pages already shown and grade only the submitted quiz. The session validates the result. TeachPad runs the loop itself with low thinking and at most four model calls per turn.
  - `src/wording.rs` holds tutor instructions and messages. `src/pace.rs` sets the two playback speeds.
- `crates/teachpad-server/` - the Axum router: the UI files, the socket and a command route. Its build script runs `ui/build.mjs`, and the bundle is embedded into the binary.
  - `src/library.rs` synchronizes the catalog, opens local packs by digest and keeps a bounded set of lesson sessions. `src/pack.rs` validates archives and serves website assets. The server embeds the app shell only.
  - `src/serve.rs` holds `bind`, which opens the loopback listener, and `serve`, one future that its caller runs. It stops on the caller's signal and ends when every socket has closed.
  - `src/app.rs` joins the routes, holds shared state and bounds ordinary HTTP requests. `src/assets.rs` serves three named UI files. Debug and release embed the same files. The optional live folder accepts regular files only. `src/commands.rs` is `POST /commands`.
  - `src/socket.rs` upgrades `/ws`. In `src/socket/relay.rs` one task reads actions and sends snapshots concurrently. Each reader pulls changes from its own cursor after the previous batch drains. Shutdown, peer closure or an error ends both halves. Writes and the final close have deadlines. An idle reader can stay connected.
  - `src/cross_site.rs` guards the socket and the command route against other sites, `src/csp.rs` stamps the content policy on every response, and `src/error.rs` holds the refusals sent over HTTP.
  - `examples/serve.rs` starts the library or a local preview for a browser.
- `crates/teachpad-desktop/` - the Tauri app.
  - `src/run.rs` opens the listener, starts the server on Tauri’s runtime and opens a window on its loopback address. It starts a root tutor for a direct preview. Closing the window signals shutdown.
  - `src/navigation.rs` is the navigation policy: the window loads only the app's own address, and any other link opens in the system browser. The page has no access to Tauri's API, so links are handled in Rust.
  - `src/main.rs` only calls `run` and returns its exit code. `app-icon.png` is the source of the files in `icons/`, made with `cargo tauri icon`.
- `crates/teachpad-installer/` - the build tool behind the alias `cargo installer`. It builds the installers of one target with the Tauri bundler and copies each one into `target/installer/<target>/` under its release name. The app's crates stay independent of it.
  - `src/platform.rs` holds the four targets, the system each one is built on, the formats it gets, and the one definition of the release file names. `src/args.rs` reads the command line.
  - `src/tauri.rs` builds the command line of the Tauri CLI, the copy that `npm ci` installs under `ui/node_modules`, and tells it the target folder, so the build writes where the tool reads. `src/collect.rs` clears the folders a build writes to, and afterwards finds the one file each bundler left and copies it.
  - `src/run.rs` holds `run`: the steps in order and the exit code. Each child process starts through a closure, so the tests record every command and write the files a real build would.
- `ui/` - the TypeScript UI. `ui/src/main.ts` is the entry point. `ui/src/tokens.css` holds the layer order, the reset and the two palettes. `ui/src/page/` is the textbook side and `ui/src/chat/` is the tutor side, and each component keeps its CSS file beside it. `ui/build.mjs` bundles them into three files and copies the icon sprites out of the design files.
  - `src/main.ts` selects the library or the lesson view. The lesson view builds both panes and connects its socket. `src/page/website.ts` manages the frame and its message port.
  - `src/lesson-bar.ts` owns the common navigation and two optional lesson actions. The footer shares a grid row with `src/chat/status.ts`, which combines the shared tutor state with this window's recording state.
  - `src/chat/dictation.ts` captures a recording and converts it to mono PCM for the server's `POST /speech` route. The server's `src/speech.rs` shares Runvil Speech workers across requests. Only the originating composer gets the transcript, as an editable draft.
  - `teachpad-session/src/wire.rs` derives `src/wire.generated.ts` from the Rust frames in a test. Quiz schemas use the serialized views so the key stays private. `src/protocol.ts` infers types from the generated Zod schemas and checks incoming frames.
  - `src/socket.ts` retries a lost connection with jittered exponential backoff. Only a valid frame resets automatic retries. Once the wait budget runs out, the chat offers a manual reconnect. A reconnect reads a fresh snapshot and never resends student actions.
  - `src/wording.ts` holds every fixed line the student reads, and `src/dom.ts` the helpers that build nodes.
  - `src/markdown.ts` turns markdown into nodes: marked, then DOMPurify, then the classes of the design. Raw HTML and images in the source are left out.
  - `src/page/page-view.ts` keeps one element tree per page and matches blocks by id, so a page frame redraws only the blocks that changed. `src/page/scroll-cues.ts` is the scroll viewport, and `src/page/blocks/` holds one renderer per kind of block.
  - `src/chat/chat-view.ts` draws the chat. A chat only grows, so it draws the entries it has yet to draw. `src/chat/composer.ts` is the edit box with its four looks, and `src/chat/chips.ts` the suggestion chips.
  - `test/helpers/boot.mjs` runs the built bundle in jsdom with a scripted socket, and `test/helpers/skeleton.mjs` turns an element into the text that the markup tests compare with the design files.
- `design/` - the library, textbook and chat design references. They link the CSS files under `ui/src`, so the look has one home, and the bundle uses icons from the textbook and chat designs.
- `.github/workflows/` - the two workflows.
  - `ci.yml` runs the checks of `AGENTS.md` on every pull request and on every push to `master`. Its last job, `ci-green`, succeeds only when every other job did.
  - `release.yml` builds the installers of the four targets with `cargo installer` and checks each one on the runner that built it: the Windows setup installs, each disk image holds the app for its processor with an ad hoc signature that verifies, the Debian package installs in a bare container, and the AppImage unpacks. Then it starts each app the way a user does, and the page in the app's window has to connect back to the app. `.github/installers/` holds that check as two scripts, `launch.ps1` for Windows and `launch.sh` for macOS and Linux. Its `assemble` job gathers the five files with `SHA256SUMS` and the release notes, which are the section of `CHANGELOG.md` for the version. A `vX.Y.Z` tag publishes that set, and a pull request or a manual run ends after `assemble`.

## Invariants

- **Lesson ownership.** A packed website owns its own interaction rules. The server opens only a digest listed in the active catalog. A script uses the session’s page commands, which expose quiz option states to the renderer.
- **One home for the look.** The CSS files under `ui/src` are read by the design files and bundled by the app.
- **Scripted pages only grow.** A command adds to the newest page. Marking a quiz is the one change to an existing block.
- **Textbook Markdown.** `ui/src/markdown.ts` turns markdown into sanitized HTML. All other text goes in as plain text.

## Cross-cutting concerns

- **Wording.** Text the student reads lives in `ui/src/wording.ts`. Text a model reads (receipts, refusals and reports of student actions) lives in each Rust crate's `wording.rs`.
- **Errors.** Each kind of failure has its own opaque error type. An error is logged or returned, and the layer that handles it is the one that logs it.
- **Logging.** The libraries log with `tracing`. The binaries install the subscriber, which shows the info level and above. The server logs each socket it opens and closes at the info level, so a running app shows the moment the page in its window connects. The release run checks that the installed window reaches the local server.
- **Tests.** Rust unit tests sit in the file under test, and tests of a crate's public API sit in one binary at `tests/it/main.rs`. UI tests load the built bundle into jsdom. The Rust and UI tests share student frames and check generated schemas. The UI constructs synthetic page and chat frames for the design comparisons. Neither suite needs a lesson repository.
