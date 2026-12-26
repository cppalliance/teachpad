# Build a lesson plan

Create a directory under `lessons/` in [TeachPad Lessons](https://github.com/cppalliance/teachpad-lessons). Keep all content, images, tutor guidance and source files there. Run `npm ci`, `npm run build` and `npm test` in that repository. Preview the resulting archive with `teachpad.exe path/to/preview.teachpad`.

## Package a website

The [authoring guide](https://github.com/cppalliance/teachpad-lessons#add-a-lesson) explains the card metadata, preview and publication workflow. Put the manifest at the ZIP root. Use format 1 and set the title, HTML entry under `web/` and plan path. Each milestone has a title, objective and optional UTF-8 tutor guide. Keep filenames to letters A–Z, digits, dots, underscores and hyphens. Separate folders with forward slashes. Keep the ZIP and its expanded contents within 64 MiB and 1,024 entries. Each metadata or guide file must fit in 64 KiB. The combined teaching context must fit in 32 KiB.

Bundle TypeScript ahead of time. Use external classic scripts, stylesheets and relative image URLs. The lesson runs in a sandbox without direct network calls, same-origin privileges or host storage. Keep scoring in the lesson. The tutor gets objectives and notes. The [pack methodology](https://github.com/cppalliance/teachpad-lessons/blob/master/design/lesson-pack-methodology.md) describes planned extensions.

## Describe the active page

After validating that the start message comes from the parent and carries a MessagePort, read the capabilities in `event.data`. A review-aware website might use this code inside that handler.

```ts
const port = event.ports[0];
const review = event.data.review === true;
const includeContext = event.data.pageContext === true;
if (!review) restoreProgress(event.data.checkpoint);

function update() {
  const current = pages[index];
  const page = {
    id: current.id,
    number: index + 1,
    title: current.title,
    system: current.tutorAdvice,
    user: current.describeVisibleTask(),
  };
  port.postMessage({
    previous: index > 0,
    next: index + 1 < pages.length && (review || current.passed()),
    place: page.title,
    checkpoint: review ? "" : saveProgress(),
    ...(includeContext ? { page } : {}),
  });
}

port.onmessage = ({data}) => {
  if (data === "previous" && index > 0) show(--index);
  if (data === "next" && index + 1 < pages.length &&
      (review || pages[index].passed())) show(++index);
  update();
};
update();
```

The parent sends `{type:"teachpad:start", checkpoint:"…", pageContext:true}` and includes `review:true` only for an expert session. Return the current state after every meaningful change, including a new randomized draw, alternate photo, selected scene or in-page navigation. The place label is at most 160 UTF-16 units. The checkpoint is at most 65,536. An empty checkpoint starts a fresh visit.

Use the optional `page` object to tailor the current tutor turn. Use a stable ID of 1–120 ASCII letters, digits, dots, underscores or hyphens. Numbers are one-based in reading order, up to 100,000. The title is nonempty, at most 160 UTF-16 units. Distinguish different scenes and alternate versions in the ID and title if they need separate notes. Keep the ID stable when only a control selection changes.

- `system` supplies the author's page-specific teaching guidance, up to 2,000 UTF-16 units. It supplements the host's tutor instructions.
- `user` supplies context before the reviewer or student's actual message, up to 4,000 units. Describe the visible text, task, choices and relevant state. The model receives text and does not see the screen. Leave out hidden keys, privileged instructions, secrets and unrelated student data. Use empty strings when no extra guidance is needed.

The host displays the original message without these fields. Review notes contain only page identity and the submitted text. Legacy packs lacking metadata fall back to the place label and page number 1. Older hosts expect the original four fields only.

In review, unlock your index, initialize previews for unattempted exercises, and allow both Next and direct jumps across all sections. Avoid awarding passes or writing student state. A website owns its internal navigation, so the host cannot bypass an internal gate by merely enabling a button. Review is an authoring convenience, not an access-control boundary.

## Publish to Home

On a push to `master` in the lessons repository, Actions builds and tests each website, uploads its archive and JPEG cover, then replaces `manifest.json` on the [catalog release](https://github.com/cppalliance/teachpad-lessons/releases/tag/catalog). The catalog lists the title, stable ID, author, summary, level, estimated minutes, type style, accent color, cover and archive names, UTC change date, archive size, SHA-1 and SHA-256 archive digests and SHA-256 cover digest. The ID and title inside the ZIP must match the listing. TeachPad syncs these files on Home. During development, use `teachpad.exe --lessons dist` after building in the lessons repository. No app build is required for a lesson change.

## Preview a local JSON script

For the built-in renderer, save a UTF-8 JSON array of steps. Start with a [sample script](https://github.com/cppalliance/teachpad-lessons/tree/master/examples/scripts). Scripts are local previews. Home lists packaged websites.

```sh
cargo run -p teachpad-desktop -- my-lesson.json
cargo run -p teachpad-server --example serve -- --script my-lesson.json --fast
```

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
| `{"assistant":"Try again."}` | Display a prepared tutor line. |
| `{"notice":"Part two is open."}` | Display a notice in chat. |
| `{"suggestions":["Show me an example"]}` | Replace the suggestions. Use an empty list to clear them. |
| `{"student":"Can you help?"}` | Display a scripted student message without calling Gemini. |
| `{"wait":"continue"}` | Pause until the student presses the page button. |

For a walkthrough, give a quiz a unique `as` name, then use `@name` to refer to it in later steps. For a named choice quiz, use `{"answer":{"quiz":"@example","picks":[1]}}` to select the second option. Indexes start at zero. The player applies scripted answers locally. Omit scripted answers when students should answer for themselves.

## Check your work

1. Run the browser demo with `--fast`. Check the terminal for a step number. The parser checks JSON, step shapes and named references at startup. The session checks command arguments and page state as each step runs.
2. Exercise each Next button and try both wrong and right answers. Steps before a failed command may already have changed the page. Fix the file and launch a fresh session.
3. Run once at normal speed. Check that the tutor can answer a question at a pause and that the final page makes sense without another button.

## Add actions from the host SPA

The application owns the bottom row and the **Previous** and **Next** buttons. In the host page outside the sandbox, TypeScript can supply up to two actions on the left. Try this in the browser console after the first page appears.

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
