# Changelog

The releases of TeachPad, newest first. Each release lists its changes under Added, Changed, Deprecated, Removed, Fixed and Security.

## [Unreleased]

### Changed

- TeachPad opens the lesson library by default. The [lesson repository](https://github.com/cppalliance/teachpad-lessons) publishes the catalog and packs separately. A local archive or JSON script can still open directly.

### Removed

- The app no longer includes a default lesson. Its tests build small protocol fixtures in memory.

## [0.1.0] - 2026-11-22

The first release introduced scripted pages and a stand-in tutor.

The installers are unsigned, so each system asks before it opens one. The [Install section of the README](https://github.com/cppalliance/teachpad#install) shows the way past each prompt.

### Added

- **Page commands.** A host fills the textbook page through 21 commands: text and footnotes, bar charts, tree diagrams and timelines, the boxes (tip, key idea, remember, tailored for you, hint and milestone), progress and success marks, and a Continue button.
- **Quizzes.** Pop quizzes with one right option or several, short answers, short essays and Try It code boxes. The quiz rules and the answer key stay in Rust, and the host marks the written answers.
- **Chat.** A tutor chat beside the page, with markdown messages, typing dots, suggestion chips and a composer.
- **Desktop app.** One Tauri window on an in-process loopback server. A browser on the same address shows the same lesson.
- **Installers.** A setup program for Windows, a disk image each for Apple silicon and Intel Macs, and a Debian package and an AppImage for Linux. `cargo installer` builds them.
