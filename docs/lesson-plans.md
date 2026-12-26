# Build a lesson plan

Start with [Sharing oranges](../samples/sharing-oranges.json). The student works out how to share 12 oranges among four friends, checks a choice, then explains the reasoning on a second page. The first page works offline. Written feedback on the second page requires the [live tutor](using-teachpad.md#connect-the-tutor).

**This build reads a UTF-8 JSON script.** The ZIP format with a custom website, TypeScript, embedded prompts and adaptive gates is a [design proposal](../design/lesson-plans.md). You can use any authoring tool that produces the JSON described here.

## Write and run a first lesson

Save the following as `my-lesson.json` in the repository root. The top level is an array. Each object performs one step.

```json
[
  { "tool": "new_page", "args": { "section_title": "Sharing oranges" } },
  { "tool": "exposition", "args": {
    "markdown": "Four friends share **12 oranges** equally. Give each friend one orange per round until the basket is empty."
  } },
  { "assistant": "Try the question first. Ask me for a hint if you get stuck." },
  { "suggestions": ["What is one round?", "Can you give me a hint?"] },
  { "tool": "pop_quiz", "args": {
    "question": "How many oranges does each friend get?",
    "options": [
      { "text": "4", "correct": false, "feedback": "Four counts the friends. How many rounds can they finish?" },
      { "text": "3", "correct": true, "feedback": "Three rounds use all 12 oranges." }
    ]
  } },
  { "tool": "continue_button", "args": { "label": "Check the reasoning" } },
  { "wait": "continue" },
  { "tool": "new_page", "args": { "section_title": "Check the reasoning" } },
  { "suggestions": [] },
  { "tool": "exposition", "args": { "markdown": "Each of the four friends has three oranges. Multiply to check that all 12 are accounted for." } },
  { "tool": "short_answer", "args": { "question": "Why does 4 × 3 = 12 check the result of 12 ÷ 4?" } }
]
```

After [setting up TeachPad](using-teachpad.md#start-a-session), choose one of these commands from the repository root.

```sh
cargo run -p teachpad-desktop -- my-lesson.json
cargo run -p teachpad-server --example serve -- --script my-lesson.json --fast
```

For the browser demo, open the address printed in the terminal. Pick **4** to see the hint, then **3** to solve the quiz. Press **Next** to open **Check the reasoning**. You should see a new page, a written question and no suggestion chips. Edit the file and restart the process to try a change.

## Decide what happens on each page

- Start with `new_page`. Give it a `section_title`. Optional `chapter_number` is an integer and `section_number` is a string such as `"1.2"`. Chapter information carries forward until changed.
- Add blocks in reading order. Use `exposition` for Markdown paragraphs, subheadings, lists, tables and fenced code. The renderer omits raw HTML and images. Pair a marker such as `[^1]` with a `footnote` on the same page.
- Place `continue_button` immediately before `{"wait":"continue"}`, then start the next page with `new_page`. The label describes the transition in the lesson record. The app always shows **Next**. The wait pauses playback. Without a wait, the player keeps going. A wait without an available button leaves the student stuck.
- A student may continue without passing a quiz. The `milestone`, `progress` and `section_complete` blocks display information. They do not enforce mastery. End the last page without a wait to leave the tutor available.

The [JSON catalog](routes.json) contains a request example for each of the 21 page commands under `commands`. Copy a command's `example` into the script as one step. Replace sample IDs with references to your own blocks.

| Goal | Commands |
| --- | --- |
| Organize the lesson | `new_page`, `continue_button` |
| Explain or illustrate | `exposition`, `footnote`, `bar_chart`, `tree_diagram`, `timeline` |
| Draw attention to an idea | `tip`, `key_idea`, `remember`, `tailored_for_you`, `hint` |
| Ask for work and give feedback | `pop_quiz`, `short_answer`, `short_essay`, `try_it`, `quiz_result` |
| Show progress | `milestone`, `progress`, `section_complete`, `success` |

## Choose how to check an answer

**Multiple choice.** Supply two to six options with `text` and a Boolean `correct` on each. Mark exactly one correct for a single choice. Add `"multiple": true` inside `args` for select-all, with at least one correct option. Give each wrong option feedback that helps the student try again. The lesson file contains the key, so someone with the file can read it.

**Written work.** Use `short_answer` for a sentence or `short_essay` with a target `words` count for a longer response. Use `try_it` for an editable line of code. Its Run button submits the text for feedback. TeachPad does not execute the code. For live work, let the tutor grade the submission. A fixed `quiz_result` step can run before the student submits anything and stop the script.

## Write chat or demonstrate a completed attempt

These steps belong to the script player. The HTTP command route accepts only `tool` and `args`.

| Step | Effect |
| --- | --- |
| `{"assistant":"Try drawing four circles."}` | Display a prepared tutor line. |
| `{"notice":"Part two is open."}` | Display a notice in chat. |
| `{"suggestions":["Show me an example"]}` | Replace the suggestions. Use an empty list to clear them. |
| `{"student":"Why four?"}` | Display a scripted student message without calling Gemini. |
| `{"wait":"continue"}` | Pause until the student presses the page button. |

For a walkthrough, give a quiz a unique `as` name, then use `@name` to refer to it in later steps. This keeps the example working when another block is inserted above it. Here is a complete scripted attempt.

```json
[
  { "tool": "new_page", "args": { "section_title": "Worked example" } },
  { "tool": "short_answer", "as": "share", "args": { "question": "What is 12 ÷ 4?" } },
  { "answer": { "quiz": "@share", "text": "3" } },
  { "tool": "quiz_result", "args": {
    "quiz": "@share", "verdict": "correct", "feedback": "Yes. Four groups of three make twelve."
  } }
]
```

For a named choice quiz, use `{"answer":{"quiz":"@fruit","picks":[1]}}` to select the second option. Indexes start at zero. The player applies scripted answers locally. Omit scripted answers when students should answer for themselves.

## Check your work

1. Run the browser demo with `--fast`. Check the terminal for a step number. The parser checks JSON, step shapes and named references at startup. The session checks command arguments and page state as each step runs.
2. Exercise each Next button and try both wrong and right answers. Steps before a failed command may already have changed the page. Fix the file and launch a fresh session.
3. Run once at normal speed. Check that the tutor can answer a question at a pause and that the final page makes sense without another button.

For more examples, see [the built-in straw poll](../samples/straw-poll.json) and [the component showcase](../samples/contact-sheet.json).

## Add actions from the lesson SPA

The application owns the bottom row and the **Previous** and **Next** buttons. In the running SPA, TypeScript can supply up to two actions on the left. Try this in the browser console after the first page appears.

```js
window.teachpad.setLessonActions([
  { label: "Read again", run: () => document.querySelector(".scroller:not([hidden])").scrollTo(0, 0) },
]);
```

Calling it again replaces both actions. Pass an empty array to clear them. Each action needs a nonempty label and a function and can have `disabled: true`. Invalid input throws before replacing the existing buttons. Changing pages clears the actions.

```js
window.addEventListener("teachpad:navigate", (event) => {
  if (event.detail.direction === "next" && hasAnotherExercise()) {
    event.preventDefault();
    showNextExercise();
  }
});
```

The example assumes the SPA supplies those two exercise functions. The event direction is `previous` or `next`. Cancel it synchronously to handle an internal step. Otherwise TeachPad navigates or sends the script's Continue signal. Disabled controls send no event. This API runs in the current application page. JSON lesson scripts do not execute JavaScript.
