# Lesson library

> When you run the Teachpad, it shows a home screen. It shows all of the lesson plans that it knows about. Each lesson plan has, like, a little image, a little card, a nice-looking title, different fonts and styles, the author, and then you could click on that and then you start the lesson. And we need a button to go back to this screen at any time.

The user requested one loose directory per lesson in cppalliance/teachpad-lessons, a rolling GitHub Actions release and no bundled lessons in the app. TeachPad should get the catalog and covers on Home, download the selected ZIP on demand, and load it with the existing tutor and sandbox. Keep local author previews working. Test the empty catalog, failure and retry, invalid downloads, opening, returning and resuming. The lesson viewer should center a photograph when zooming.

## Updated startup behavior

The user subsequently requested automatic synchronization of every lesson. Launching TeachPad should compare publication dates and SHA-1 hashes with local copies, update the library, and open packs locally. Keep SHA-256 verification as well. A developer can run `teachpad.exe --lessons <folder>` to use a locally built catalog exclusively.

## Results

The app starts on Home in both launchers. The catalog, loose lessons, photographs, research, authoring examples, production records and publication workflow live in [TeachPad Lessons](https://github.com/cppalliance/teachpad-lessons). GitHub Actions publishes to the rolling [catalog release](https://github.com/cppalliance/teachpad-lessons/releases/tag/catalog). Previous Git history remains intact.

The revised startup requirement supersedes downloading a single selection. Home syncs every archive and cover. The server checks dates and both requested archive digests, verifies the ZIP and switches the local manifest only after all files are ready. A failed update can use the previous verified library. The development switch reads a build directory without contacting the public repository. A local archive or JSON script can still open directly. Up to three opened tutor sessions stay in memory. A checkpoint is scoped to the tab and archive digest. These are separate from persistent lesson files.

The desktop release opened the published library and the local build. Both passed opening a card, advancing, returning Home and resuming. A second sync reused the archive. The Windows launch check passed. The server tests cover two simultaneous listings, an interrupted update, retry, stale dates, damaged files, offline restart, unsafe paths, origin checks and local-only development.

The Rust workspace passed 265 tests with the live provider test ignored. Both browser launcher tests and 108 UI tests passed. Formatting, Clippy, rustdoc, cargo deny and cargo audit passed. The audit reported 12 allowed warnings. The lessons repository passed 27 tests and 652 browser checks including centered zoom, pin placement and answer guidance. No physical iPad test was performed.
