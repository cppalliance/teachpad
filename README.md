<div align="center">

# TeachPad

**A living textbook with a tutor beside every lesson.**

[![CI](https://github.com/cppalliance/teachpad/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/cppalliance/teachpad/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/cppalliance/teachpad?display_name=tag&label=release)](https://github.com/cppalliance/teachpad/releases/latest)
[![License](https://img.shields.io/badge/license-BSL--1.0-blue.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)](https://github.com/cppalliance/teachpad/releases/latest)

</div>

TeachPad puts an interactive lesson on the left and a live tutor chat on the right. Pick a lesson from the library, work through its pages, and ask the tutor for help as you go.

<table>
<tr>
<td width="33%"><img src="images/ipad-winter-index.png" alt="Snow biome index page introducing the snowshoe hare, American red squirrel and white-tailed deer"></td>
<td width="33%"><img src="images/ipad-winter-trail.png" alt="Winter lesson investigation page with an interactive snow track activity"></td>
<td width="33%"><img src="images/ipad-winter-practice.png" alt="Winter lesson track identification practice with feedback"></td>
</tr>
<tr>
<td align="center"><sub>Snow biome index</sub></td>
<td align="center"><sub>Track investigation</sub></td>
<td align="center"><sub>Practice with feedback</sub></td>
</tr>
</table>

*The original iPad-on-desk concept, showing three real screens from the playable winter lesson.*
## Documentation

- [Use TeachPad](docs/using-teachpad.md) in a desktop window or a browser.
- [Review a lesson](docs/using-teachpad.md#review-a-lesson-as-an-expert) with `teachpad.exe --review` and save page-by-page Markdown notes.
- [Build a lesson plan](docs/lesson-plans.md) and preview a local pack.
- [SPA server routes](docs/routes.json) lists HTTP and WebSocket operations, payloads and retry rules in JSON for LLMs and other clients.

## Install

Download the file for your system from the [latest release](https://github.com/cppalliance/teachpad/releases/latest):

- Windows: `TeachPad_0.1.0_x64-setup.exe`
- macOS on Apple silicon: `TeachPad_0.1.0_aarch64.dmg`
- macOS on Intel: `TeachPad_0.1.0_x64.dmg`
- Debian 12, Ubuntu 22.04 and newer: `TeachPad_0.1.0_amd64.deb`
- Other Linux distributions: `TeachPad_0.1.0_amd64.AppImage`

`SHA256SUMS` on the same page holds the SHA-256 hash of each file.

The installers are unsigned, so each system asks before it opens one:

- **Windows.** Windows shows "Windows protected your PC". Choose More info, then Run anyway. The setup installs for the current user.
- **macOS.** Open the disk image and drag TeachPad into Applications. macOS blocks the first launch. Open System Settings, then Privacy & Security, and choose Open Anyway beside the line about TeachPad. If macOS reports the app as damaged, run `xattr -dr com.apple.quarantine /Applications/TeachPad.app` and open it again.
- **Linux.** Install the package with `sudo apt install ./TeachPad_0.1.0_amd64.deb`. For the AppImage, make the file executable with `chmod +x TeachPad_0.1.0_amd64.AppImage` and run it.

## Run it

To run from source, install the [toolchain](#toolchain), run `npm ci` once in `ui/` and return to the repository root. Choose one of these commands.

| Open | Command |
| --- | --- |
| Desktop library | `cargo run -p teachpad-desktop` |
| Library in a browser | `cargo run -p teachpad-server --example serve` |
| Local catalog in the desktop app | `cargo run -p teachpad-desktop -- --lessons ../teachpad-lessons/dist` |
| Local catalog in a browser | `cargo run -p teachpad-server --example serve -- --lessons ../teachpad-lessons/dist` |
| Local file in the desktop app | `cargo run -p teachpad-desktop -- path/to/lesson.teachpad` |
| Local file in a browser | `cargo run -p teachpad-server --example serve -- --script path/to/lesson.teachpad` |

For the browser, open the loopback URL printed in the terminal.

**Public library.** At startup and on **Refresh**, TeachPad checks the [GitHub catalog](https://github.com/cppalliance/teachpad-lessons/releases/tag/catalog) and synchronizes every lesson to disk. The first run needs an internet connection and may take a while. TeachPad compares UTC update times and SHA-1 and SHA-256 hashes to identify changes. It verifies the archives before use. **Start lesson** opens the local copy.

If the public library is unavailable, TeachPad shows an offline indicator and uses the last verified local library. If no copy is available, reconnect and choose **Try again**. The live tutor still needs a connection.

**Local library.** Build the [lessons repository](https://github.com/cppalliance/teachpad-lessons#build-and-preview) and point `--lessons` at its `dist` folder. On Windows, for example, run `teachpad.exe --lessons "C:\work\teachpad-lessons\dist"`. The folder must contain `manifest.json`, the covers and the archives it lists. This mode reads the catalog and assets exclusively from that folder and makes no GitHub requests. After rebuilding the catalog, choose **Refresh**.

**Single file.** Pass a `.teachpad` or `.zip` archive directly, or use a JSON script. Leave archives zipped. A file argument and `--lessons` cannot be combined.

The browser server accepts `--port <number>` for a fixed port and `--fast` to skip script pacing. For UI development, run `npm run watch` in `ui/` and pass `--ui ui/dist` to the server so refreshing picks up edits.

To test the textbook renderer, start a local JSON script and send a page command to its server, replacing `<port>` with the printed port.

```text
curl -X POST http://127.0.0.1:<port>/commands -H "content-type: application/json" -d "{\"tool\": \"success\", \"args\": {\"text\": \"Nice work.\"}}"
```

The command and socket routes accept browser requests from the page's own loopback origin, including its port. Native clients can omit `Origin`. A command that returns HTTP 408 timed out before it ran and can be retried. If the connection drops without a reply, check the current page before repeating the command. A disconnected UI retries automatically for up to a minute of accumulated waits, then offers **Reconnect to TeachPad**.

## Ask the tutor

Open a lesson and ask “Can you give me a hint?” Include the part you are looking at. The tutor cannot see the contents of the lesson frame.

TeachPad uses **Gemini 4 Hydrogen with low thinking** routed through the local `runvil serve` daemon (auto-started on demand, or targeted via `RUNVIL_GATEWAY_URL` and `RUNVIL_GATEWAY_TOKEN`). TeachPad never holds raw provider API keys; configure Gemini with `runvil login`. Local page rendering and scripted multiple-choice feedback work offline. Live requests send Gemini the conversation and the available lesson context. A pack supplies its title and tutor notes. For a script the tutor sees the current textbook page and can ask for earlier pages in the session.

If a reply fails, you can send the question again. If grading a scripted answer fails, follow the retry instruction in chat (for example, `retry b1`). The original submission stays in memory and a retry costs no extra quiz attempt. Each retry can make another provider request.

To exercise the WebSocket and tutor together, run `cargo test --locked -p teachpad-server live_hydrogen_chat -- --ignored`. This uses your Gemini account for a synthetic lesson. The normal test suite uses a local provider fixture.

## Check it

From the repository root:

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo doc --workspace --no-deps --all-features
```

Set `RUSTDOCFLAGS` to `-D warnings` for the docs build. A plain `cargo test` covers the three crates that need only Rust.

After changing the Rust wire types, regenerate the browser schemas from the repository root and review the diff in `ui/src/wire.generated.ts`. The normal workspace tests fail if that file is stale. In PowerShell, run

```powershell
$env:TEACHPAD_UPDATE_FIXTURES = '1'
try { cargo test -p teachpad-session wire_schema }
finally { Remove-Item Env:TEACHPAD_UPDATE_FIXTURES }
```

In a POSIX shell, run `TEACHPAD_UPDATE_FIXTURES=1 cargo test -p teachpad-session wire_schema`.

From `ui/`:

```text
npm install
npm run check
```

`npm run check` runs the type check, oxlint, Stylelint, Prettier and the tests. `npm test` builds the bundle first.

The dependencies, from the repository root, with `cargo-deny` and `cargo-audit` installed:

```text
cargo deny check
cargo audit
```

`deny.toml` holds the allowed licenses and sources. CI runs all of these checks on every pull request and on `master`. It also runs the Nu HTML Checker on the design files and the app page.

## Build an installer

From the repository root:

```text
cargo installer
```

It builds the installers for this machine with the Tauri bundler and prints the path of each one. The files land in `target/installer/<target>/`:

- Windows (`x86_64-pc-windows-msvc`): `TeachPad_<version>_x64-setup.exe`
- macOS on Apple silicon (`aarch64-apple-darwin`): `TeachPad_<version>_aarch64.dmg`
- macOS on Intel (`x86_64-apple-darwin`): `TeachPad_<version>_x64.dmg`
- Linux (`x86_64-unknown-linux-gnu`): `TeachPad_<version>_amd64.deb` and `TeachPad_<version>_amd64.AppImage`

`cargo installer --target <triple>` builds for another target of the same system. An Apple silicon Mac builds the Intel installer that way, after `rustup target add x86_64-apple-darwin`.

The build writes into `target/` at the repository root, or into the folder that `CARGO_TARGET_DIR` names.

What it needs:

- Node on the `PATH`, and `npm ci` run once in `ui/`. That installs the Tauri CLI at the version pinned in `ui/package.json`.
- On Linux, the packages `libwebkit2gtk-4.1-dev`, `libssl-dev`, `librsvg2-dev`, `patchelf` and `xdg-utils`.

The installers are unsigned, and the macOS app has an ad hoc signature.

## Release it

A release is a `vX.Y.Z` tag on `master` that names the workspace version.

1. Set the new version: `version` under `[workspace.package]` and the internal entries under `[workspace.dependencies]` in `Cargo.toml`, then `cargo check --workspace` for `Cargo.lock`, and `npm version <version> --no-git-tag-version` in `ui/`.
2. Add a `## [<version>] - <date>` section to `CHANGELOG.md`, and put the new file names into the Install section of this file.
3. Land the change on `master` through a pull request. The pull request builds and checks all five installers.
4. Tag the landed commit and push the tag to `cppalliance/teachpad`:

```text
git tag -a v0.2.0 -m "TeachPad 0.2.0"
git push <remote> v0.2.0
```

`.github/workflows/release.yml` then builds the installers again, checks each one on the runner that built it, starts each app to see the page in its window connect, and publishes them with `SHA256SUMS`. The section of `CHANGELOG.md` becomes the release notes. A tag that names another version than the workspace stops the run before anything is built. Only `cppalliance/teachpad` publishes: the same tag in a copy of the repository builds and checks the installers and stops there.

## Layout

- `design/` - the design reference files for Home, the tutor and textbook pages. The app must match them. `adaptive-learning-research.md` is the research report on how to build the lesson-plan builder and the tutor, and `research/` holds the nine files of research notes behind it.
- `crates/teachpad-session/` - the lesson model, the chat transcript and the session handle that a host drives.
- `crates/teachpad-demo/` - the script player and Gemini tutor. The [script API](crates/teachpad-demo/src/script.rs) describes each JSON step.
- `crates/teachpad-server/` - the loopback server for the library, lesson archives, UI and sockets.
- `crates/teachpad-desktop/` - the Tauri app. Its binary is named `teachpad`.
- `crates/teachpad-installer/` - the build tool behind `cargo installer`. It makes the installers for Windows, macOS and Linux.
- `ui/` - the TypeScript UI, bundled by esbuild.
- `.github/workflows/` - `ci.yml` runs the checks on every pull request and on `master`. `release.yml` builds and checks the installers, and publishes them when a `vX.Y.Z` tag is pushed.
- `.github/installers/` - the launch check of the release run: it starts an installed app and waits for the page in its window to connect.
- `.githooks/` - the pre-commit and pre-push hooks. `CONTRIBUTING.md` says how to turn them on.
- `plan/` - the plans that the repository was built from, each with a record of what its build found.

`ARCHITECTURE.md` explains how the parts fit together, `AGENTS.md` holds the rules for working in this repository, `CONTRIBUTING.md` says how to set up and what a pull request has to pass, and `CHANGELOG.md` lists the changes of each release.

## Toolchain

- Rust 1.99, pinned in `rust-toolchain.toml`.
- Node 24.15 or newer, with npm.
- The Tauri 2 prerequisites for your platform, for the desktop crate.

## License

Boost Software License 1.0. See `LICENSE`.