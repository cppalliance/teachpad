# Use TeachPad

Open TeachPad. On **Home**, choose a card by its cover, title, author, level and estimated time. Select **Start lesson**. TeachPad opens the verified local copy beside the tutor. Select **Home** at any time to return to the library.

## Start a session

**Installed app.** Launch TeachPad from your applications menu. The [installation guide](../README.md#install) lists the downloads. If you already have a built Windows executable, you can open `teachpad.exe` directly.

**From source.** Install the [toolchain](../README.md#toolchain). Run `npm ci --prefix ui` once from the repository root. Then choose one command in that directory.

| What you want | Command | How to stop |
| --- | --- | --- |
| A desktop window | `cargo run -p teachpad-desktop` | Close the window |
| A browser session without a desktop window | `cargo run -p teachpad-server --example serve` | Press Ctrl+C in the terminal |

Both commands serve the same single-page application on your computer. Each launch creates a **separate session**. To see the desktop session in a browser, open the exact `http://127.0.0.1:…` address printed by that desktop process. For the browser demo, open the address printed by the demo. The port can change on every launch.

## Find and resume lessons

Home checks the [public catalog](https://github.com/cppalliance/teachpad-lessons/releases/tag/catalog) and syncs every lesson and cover to disk. The first launch needs an internet connection. On Windows, the library lives in `%LOCALAPPDATA%\TeachPad\lessons`. TeachPad compares UTC update dates, checks SHA-1 and SHA-256 for each archive and replaces missing or damaged files. Choose **Refresh** to run the check again.

If an update fails, **Offline** means the last verified library is ready to use. If there is no usable local copy, reconnect and retry. When a download fails, TeachPad keeps the previous manifest until it has verified every new file.

**Previous** and **Next** follow the lesson’s own rules. If Next is disabled, check the page for an unfinished activity. The tutor receives the author’s objectives and notes. Describe the current screen when asking a question.

When you return to the same published pack in this tab, a lesson that supports checkpoints can resume your work if session storage is available. A changed download starts fresh. The server keeps the three most recently opened lessons in memory, each with its own tutor conversation shared across clients at that address. Closing the process clears these sessions. Save any work you want to keep using the lesson’s own export controls.

## Review a lesson as an expert

Launch the app with `--review`. Look for **Review mode** above the chat. This switch applies to the entire window, including lessons you open after returning Home.

| Source | Command |
| --- | --- |
| Published library | `teachpad.exe --review` |
| Local build | `teachpad.exe --review --lessons C:\path\to\teachpad-lessons\dist` |
| One website archive | `teachpad.exe --review preview.teachpad` |
| Browser from source | `cargo run -p teachpad-server --example serve -- --review` |

1. Choose a lesson. In a review-aware pack use the lesson’s index to jump directly to a page, or press **Next** without solving the activity. The last page has no successor. The website controls navigation, so older packs can still have locks. Review uses a separate checkpoint. Normal student progress stays untouched.
2. Type a comment or use the microphone, then press Send. Send fixes the page for that note, even while the last audio samples are still being processed. If you stop dictation for editing, Send uses the page visible when you submit the edited text. The chat still goes to the tutor. Only the messages you submit become notes. Unsent drafts, audio and tutor replies are excluded.
3. Check the **notes saved** count. Each confirmed note updates a local Markdown file immediately. A failed write leaves the note available for **Retry**. Wait for confirmation before closing the app. Navigation can continue while the tutor replies.
4. Select **Save review** to have Gemini organize the original notes into prose, lists or tables. This separate request sends the annotated page headings and notes. Check the saved path or choose **Download Markdown** for a copy. The document follows lesson order and skips pages without notes. If formatting fails, the original notes remain available. Retry Save when the provider is available.

TeachPad manages one `review.md` for each lesson title and ID under **Documents → TeachPad Reviews**, using the home directory when there is no documents folder. The adjacent `notes.json` holds the original messages for recovery and further editing by the model. Reopening that lesson continues your review. A new note regenerates the unformatted document, so select **Save review** again when finished. Download a copy before hand-editing the Markdown. The notes stay on this computer. Anyone who can use this running review server shares the notebook.

Local JSON scripts use a different renderer. Use a packaged website for expert review.

## Preview a development library

In the [lessons repository](https://github.com/cppalliance/teachpad-lessons), run `npm ci` once and `npm run build` after editing the loose files. Point the app at the resulting directory containing `manifest.json`, covers and archives.

```powershell
teachpad.exe --lessons C:\path\to\teachpad-lessons\dist
```

Or from the TeachPad source repository, with the two repositories side by side, use `cargo run -p teachpad-desktop -- --lessons ../teachpad-lessons/dist`. For a browser session use `cargo run -p teachpad-server --example serve -- --lessons ../teachpad-lessons/dist`. Rebuild and choose **Refresh** to see a change. This mode reads only the given directory for lessons and leaves the public library alone. The optional live tutor still uses its configured provider.

## Open a local file

On Windows, drag a trusted `.teachpad` archive onto `teachpad.exe`. Leave it zipped. To preview from source, replace the filename below with the path to your archive or JSON script. Local previews do not need a catalog connection.

```sh
cargo run -p teachpad-desktop -- preview.teachpad
cargo run -p teachpad-server --example serve -- --script preview.teachpad
```

## Work through a script lesson

1. Choose a quiz option and press **Check answer**. A wrong choice shows feedback and becomes unavailable. For a select-all question, keep the right choices and try the remaining ones.
2. Type a question or select a suggestion to send it immediately. While the tutor replies, the composer shows that it is busy. Use **Regenerate** to ask for another explanation.
3. Press **Next** at the foot of a page when it is available. Use the page controls to revisit earlier material. When asking about an earlier page, mention its page number so the tutor can retrieve it.
4. Submit a written answer when prompted. Read the feedback below it. If the tutor marks it incorrect, use **Try again** to revise it. You can still ask questions after the last page.

## Dictate a question

1. In the desktop app, press the microphone beside the message field. TeachPad grants microphone access to its own window, so WebView2 does not show a separate prompt. Windows privacy settings can still block microphone use. In the browser demo, allow access when the browser asks. Wait for the red light and **Recording…** before speaking. The label stays visible while TeachPad finishes processing the audio. Only the red light means the microphone is live.
2. Speak at the cursor or replace selected text. The draft shows the words as they arrive. Underlined words may change. The waveform next to the red light shows microphone activity. The editor is read-only until recognition finishes.
3. Press **Send** while recording to stop and send in one step. TeachPad waits for the last audio samples, transcribes the complete recording with Runvil Speech's accurate model, and sends the text along with any existing draft.
4. To review first, press **Stop** instead. The final transcript replaces the preview in place. Edit it and press **Send** or Enter when ready. Shift+Enter inserts a new line. The two-minute recording limit also stops for review.

Audio stays on this computer. First use may download the English models to `~/.runvil/speech`. If TeachPad detects no speech or transcription fails, it keeps your draft and sends nothing.

Press the stop icon while waiting for transcription to cancel. If the connection drops during recording, recording stops and the previous draft remains. If Windows privacy settings or browser permissions deny access, allow the microphone for TeachPad or the local browser page and try again.

## Read the status light

The light at the right end of the chat footer is solid green when the tutor is ready for a message. It turns solid yellow during **Thinking** and flickers yellow during **Receiving** as the reply appears. When the reply finishes, the light returns to solid green. With reduced motion enabled, yellow stays steady. A gray light indicates a disconnected session or a failed request. Gemini credentials are checked on demand.

Scroll up to read earlier messages or return to the bottom to follow the reply.

## Connect the tutor

The lesson and choice quizzes work offline. Chat and written feedback use **Gemini 4 Hydrogen with low thinking**. TeachPad connects to the local `runvil serve` daemon when you first need the tutor, auto-starting it when needed, so TeachPad never holds provider API keys directly. Configure Gemini in Runvil with `runvil login` and start chatting. To point TeachPad at a remote Runvil Gateway instead, set `RUNVIL_GATEWAY_URL` (and `RUNVIL_GATEWAY_TOKEN` if required).

Live requests send the conversation and your question to Gemini. Script lessons also send the latest page and any work submitted for feedback. The tutor can request earlier script pages from this session. Website packs supply lesson context such as objectives and teaching notes. Keep credentials out of lesson files and chat.

| What happened | What to do |
| --- | --- |
| The tutor could not reply | Check your credentials and connection, then send the question again. A retry can make another provider request. |
| A submitted answer has no grade and chat offers a retry | Send the exact retry text shown in chat, such as `retry b1`. This reuses the submission without adding a quiz attempt. |
| The UI lost its connection | Keep the server running. The UI retries automatically and then offers **Reconnect to TeachPad**. Check the restored page before resubmitting anything. |

## Browser options

The browser demo accepts `--fast` to skip the delay between steps and `--port 8787` to request a fixed port. A lesson can still pause for Next. For UI development, run `npm --prefix ui run watch` in another terminal and pass `--ui ui/dist` to the demo.

See [Build a lesson plan](lesson-plans.md) to write your own or [the JSON route catalog](routes.json) to connect a client.
