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
3. Press **Continue to 3.3** at the foot of the first straw poll page. Use the page controls to revisit earlier material. When asking about an earlier page, mention its page number so the tutor can retrieve it.
4. Submit a written answer on the second page. Read the feedback below it. If the tutor marks it incorrect, use **Try again** to revise it. You can still ask questions after the last page.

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

The browser demo accepts `--fast` to skip the delay between steps and `--port 8787` to request a fixed port. A lesson can still pause for Continue. For UI development, run `npm --prefix ui run watch` in another terminal and pass `--ui ui/dist` to the demo.

See [Build a lesson plan](lesson-plans.md) to write your own or [the JSON route catalog](routes.json) to connect a client.
