# Use TeachPad

Open TeachPad and try the built-in **Taking a Straw Poll** lesson. Read the table on the left, then ask the tutor on the right “What does the middle column mean?” The tutor can use the table and your earlier messages to answer. You can keep talking while the lesson waits for you.

## Start a session

**Installed app.** Launch TeachPad from your applications menu. The [installation guide](../README.md#install) lists the downloads. If you already have a built Windows executable, you can open `teachpad.exe` directly.

**From source.** Install the [toolchain](../README.md#toolchain). Run `npm ci --prefix ui` once from the repository root. Then choose one command in that directory.

| What you want | Command | How to stop |
| --- | --- | --- |
| A desktop window | `cargo run -p teachpad-desktop` | Close the window |
| A browser session without a desktop window | `cargo run -p teachpad-server --example serve` | Press Ctrl+C in the terminal |

Both commands serve the same single-page application on your computer. Each launch creates a **separate session**. To see the desktop session in a browser, open the exact `http://127.0.0.1:…` address printed by that desktop process. For the browser demo, open the address printed by the demo. The port can change on every launch.

Everyone connected to one address shares the lesson, answers and chat. Refreshing the page reloads the current session. Closing a browser tab leaves the server running. **Stopping the process clears the session**, including your answers and conversation.

## Work through a lesson

1. Choose a quiz option and press **Check answer**. A wrong choice shows feedback and becomes unavailable. For a select-all question, keep the right choices and try the remaining ones.
2. Type a question or select a suggestion to send it immediately. While the tutor replies, the composer shows that it is busy. Use **Regenerate** to ask for another explanation.
3. Press **Next** at the foot of the first straw poll page. Use the page controls to revisit earlier material. When asking about an earlier page, mention its page number so the tutor can retrieve it.
4. Submit a written answer on the second page. Read the feedback below it. If the tutor marks it incorrect, use **Try again** to revise it. You can still ask questions after the last page.

## Dictate a question

1. Press the microphone beside the message field. Allow microphone access if prompted. Wait for the red light and **Recording…** before speaking. The label stays visible while TeachPad finishes processing the audio. Only the red light means the microphone is live.
2. Speak at the cursor or replace selected text. The draft shows the words as they arrive. Underlined words may change. The waveform next to the red light shows microphone activity. The editor is read-only until recognition finishes.
3. Press **Send** while recording to stop and send in one step. TeachPad waits for the last audio samples, transcribes the complete recording with Runvil Speech's accurate model, and sends the text along with any existing draft.
4. To review first, press **Stop** instead. The final transcript replaces the preview in place. Edit it and press **Send** or Enter when ready. Shift+Enter inserts a new line. The two-minute recording limit also stops for review.

Audio stays on this computer. First use may download the English models to `~/.runvil/speech`. If TeachPad detects no speech or transcription fails, it keeps your draft and sends nothing.

Press the stop icon while waiting for permission or transcription to cancel. If the connection drops during recording, recording stops and the previous draft remains. If access is denied, allow the microphone for TeachPad or the local browser page and try again.

## Read the status light

The light at the right end of the chat footer is solid green when the tutor is ready for a message. It turns solid yellow during **Thinking** and flickers yellow during **Receiving** as the reply appears. When the reply finishes, the light returns to solid green. With reduced motion enabled, yellow stays steady. A gray light indicates a disconnected session or a failed request. Gemini credentials are checked on demand.

Scroll up to read earlier messages or return to the bottom to follow the reply.

## Connect the tutor

The lesson and choice quizzes work offline. Chat and written feedback use **Gemini 4 Hydrogen with low thinking**. TeachPad looks up Gemini credentials through Runvil when you first need the tutor. If you already configured Gemini there, start chatting. Alternatively, set `GEMINI_API_KEY` in the environment that starts TeachPad and relaunch it.

Live requests send the latest lesson page, the conversation and your question or submitted work to Gemini. The tutor can also request earlier pages from this session. Keep credentials out of lesson files and chat.

| What happened | What to do |
| --- | --- |
| The tutor could not reply | Check your credentials and connection, then send the question again. A retry can make another provider request. |
| A submitted answer has no grade and chat offers a retry | Send the exact retry text shown in chat, such as `retry b1`. This reuses the submission without adding a quiz attempt. |
| The UI lost its connection | Keep the server running. The UI retries automatically and then offers **Reconnect to TeachPad**. Check the restored page before resubmitting anything. |

## Open a different lesson

Pass a JSON lesson file when starting TeachPad. These commands open the same [two-page example](../samples/sharing-oranges.json) in separate sessions.

```sh
cargo run -p teachpad-desktop -- samples/sharing-oranges.json
cargo run -p teachpad-server --example serve -- --script samples/sharing-oranges.json --fast
```

The browser demo accepts `--fast` to skip the delay between steps and `--port 8787` to request a fixed port. A lesson can still pause for Next. For UI development, run `npm --prefix ui run watch` in another terminal and pass `--ui ui/dist` to the demo.

See [Build a lesson plan](lesson-plans.md) to write your own or [the JSON route catalog](routes.json) to connect a client.
