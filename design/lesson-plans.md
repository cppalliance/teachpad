# TeachPad lesson plans

*Design proposal for discussion*

A lesson plan is a website in a ZIP file. It comes with a map of what the student can learn, advice for the tutor and a way to judge when the student is ready to move on. TeachPad runs the site beside a conversation, keeps a record of the student's work and opens the next part of the lesson when the student passes a gate.

The author decides **what counts as good work**. TeachPad makes sure **the student has done that work before moving on**. The distinction matters most when a score alone would give the wrong impression.

## A student opens a lesson

The student opens Home and chooses a lesson. The host verifies the archive, opens its website beside the tutor, and passes the saved checkpoint to the site. The student can start an exercise, ask for a hint, go Home and return to the same question. The website tells the host when to enable **Next**.

Today the author controls progression inside the website. The record, model-assisted gates and prompt endpoint below are proposals. The [worked lesson design](https://github.com/cppalliance/teachpad-lessons/blob/master/design/lesson-plans.md) shows how a quiz answer and a written explanation can disagree and why assistance matters.

## Three things we can build independently

| Product | What it owns | Who can change it |
| --- | --- | --- |
| TeachPad | The library, reader, tutor conversation, student record, gate enforcement, navigation and resume | The TeachPad team |
| A lesson plan | The website, exercises, subject knowledge, milestones, tutor guidance and criteria for passing | The lesson author |
| A lesson authoring kit | The tools, templates, libraries, prompts and checks used to make plans | Anyone, including domain experts |

**TeachPad is sealed.** The application exposes a small, versioned interface to the website. Installing a lesson cannot add a native extension, replace the conversation loop, install a model provider or grant a tool access to the machine. A lesson can invent a new kind of exercise without any of those powers.

TeachPad can publish a reference authoring kit and use it for its own lessons. A mathematics department can build a kit around plotting and typesetting. An engineering team can build one around simulators and lab exercises. They should be able to exchange lesson ZIPs without installing one another's tools.

## What the student installs

The [lesson repository](https://github.com/cppalliance/teachpad-lessons) publishes a rolling catalog, covers and ZIPs. Home checks for changes and keeps verified copies in the user's local data directory. Browsing the catalog never runs a lesson's scripts. Developers can replace the public source with a read-only build directory using `--lessons <folder>`.

An archive contains a root manifest, a learning map, optional tutor instructions and the public `web/` tree. One milestone can span several pages or exercises in the same website. The [authoring guide](../docs/lesson-plans.md) describes the current format and MessagePort contract. The [route catalog](../docs/routes.json) describes the server.

## What the website can do

Authors can supply their own HTML, CSS, graphics, controls, animations and behavior. They can use several documents or a single interactive application. TeachPad provides the surrounding navigation and tutor pane. The website owns the lesson pane.

TypeScript is a good default for the reference kit. The published site contains browser-ready JavaScript. Authors can use another language, a static site generator, hand-written files or an AI-assisted workflow. TeachPad has no dependency on their build system.

### Two ways to make the same kind of quiz

1. The author writes ten questions, each with its own choices, key and feedback. At run time the lesson chooses one unused question.
2. The author writes one question with six correct responses and thirty distractors. The lesson draws one correct response and three distinct distractors, shuffles them and remembers the resulting key.

Both can use the same control. The second produces 24,360 sets of choices before shuffling. Whether two variants test the skill independently is a judgment for the author. A change in ordering alone gives the evaluator little new evidence.

The lesson's TypeScript generates and grades these questions. **Rust does not hold the answer key.** The lesson keeps the key for the exact instance shown. It reports the question, displayed options, student's choice, outcome and any useful diagnosis. Reopening the page must restore the same question and choice order. An essay can go straight into the student's work without any local score.

### The small interface between the website and TeachPad

The following operations describe the boundary. The exact names are provisional.

| Direction | Operation | Example |
| --- | --- | --- |
| Website to TeachPad | Record an observation | The student moved a control from A to B |
| Website to TeachPad | Present an exercise and report an attempt | Record the rendered variant, response and local verdict |
| Website to TeachPad | Submit a version of an artifact | Save an essay, graph selection, program or circuit |
| Website to TeachPad | Invoke a bundled Runvil prompt | Ask for feedback on the explanation beside the exercise |
| Website to TeachPad | Request help or a gate evaluation | The student has submitted the final explanation |
| TeachPad to website | Return a prompt result or error | Match the reply to the request that started the run |
| TeachPad to website | Open or restore a milestone | Supply the entry point, saved activity state and current access |
| TeachPad to website | Deliver a permitted teaching action | Show a fresh question using an action the site declared |
| TeachPad to website | Report the gate outcome | Keep working, or offer Continue |

A site can attach subject-specific data to an event. TeachPad needs a stable event type, the activity and instance it concerns, and an intelligible description for the tutor and record. It need not understand the circuit format or how the plotting library works. It assigns the student, run, milestone, event order and time. It distinguishes claims from the website, statements by the student, tutor actions and evaluation results.

A page may **request** evaluation. It cannot award itself a pass. A request from the tutor goes through the same path.

## One record, several views of the student's work

TeachPad keeps a time-ordered record of the whole interaction. From it the application can produce a transcript for analysis, a view for the tutor and a curated Markdown file for a particular gate. Each serves a different reader.

### The record

Keep what the student saw, what they did and what happened as a result. Include page visits, generated question instances, attempts, submitted work and revisions, requests for help, hints and solutions shown, messages in both directions, tool actions, gate evaluations, transitions, pauses and returns. Give each entry a stable ID. Link large artifacts by ID and keep the actual content with the run.

TeachPad can record its own actions directly. A custom canvas looks much the same to a browser whether the student has built a circuit or drawn a doodle. The author must report the meaningful actions and supply the state needed to reconstruct them. For a drag, record the selected object and its initial and final coordinates. The authoring kit should make that as easy as recording a button press.

Preserve enough information to show the original interaction without asking a model to regenerate a reply or a website to roll the dice again. Record the lesson revision, displayed variants, prompt versions, model selections, results and the inputs each decision used. Keep website checkpoints for resuming interactive state. A transcript alone cannot restore a half-built circuit.

### The progress file

When the student asks to advance, freeze a snapshot of the relevant record. Render it as Markdown. Include the objective, attempts, assistance and artifacts in a form a teacher could review. The author can describe which work matters for this judgment. TeachPad retains the underlying history and labels omissions, missing work and the source of each entry.

The [worked example](https://github.com/cppalliance/teachpad-lessons/blob/master/design/lesson-plans.md#the-progress-file) includes submitted work, revisions, help received and evidence of independent work.

A short essay can appear in full. For a long program, a drawing or a sequence of revisions, include a description and a stable reference. An evaluation tool can fetch the original from that snapshot. If a required artifact cannot be read, report the gap. The evaluator should never have to guess what a missing attachment showed.

The Markdown is a view of the record. It can be regenerated for another purpose without losing the original work. Student-authored text stays clearly identified as evidence, even if an essay contains instructions addressed to a model.

## The tutor and the prompt service

The proposal separates two ways of working with a model. **The tutor chat always runs in TeachPad's custom Rust harness.** The Host also provides a Runvil prompt service. The lesson's TypeScript can call it directly, even if the student has never opened the chat. TeachPad itself uses the same service to evaluate gates.

```text
Tutor chat       ↔  TeachPad's Rust teaching harness  ↔  model client
Lesson website   ↔  Host prompt endpoint             ↔  Runvil run
Gate controller  ↔  Host prompt service              ↔  Runvil run
```

### Live tutoring with a TeachPad harness

TeachPad owns the interactive loop in Rust. It receives student actions, keeps the message history, decides when to invite a model response, streams replies, handles interruptions and offers tools. Moving a control need not trigger an inference call. A student can keep experimenting while the tutor stays quiet.

The harness includes the author's tutor notes as teaching guidance. They can describe when to let students experiment, which mistakes warrant a hint and how to invite a student to explain an answer.

The model judges when an experiment has turned into a struggle and what clue might help. The harness records what help actually reached the student. If the student asks for help during an independent attempt, the tutor can help and the record will show that the attempt was assisted.

Reuse the parts of Runvil that serve this loop. The [Runvil Core client guide](https://github.com/cppalliance/runvil-core/blob/master/docs/inference.md) describes direct inference with `runvil-client` and `runvil-types`, including message history, streaming, tool offers and replies. TeachPad can own the message array and the turn loop without running the Runvil Engine or Harness for chat.

Use the existing Plugin interfaces where they fit TeachPad's own tools. Check which adapters depend on the Runvil Harness before choosing them. The set of available tools belongs to TeachPad. A lesson can request a supported capability or declare an action inside its own website. A ZIP cannot install a Plugin.

### A lesson calls a bundled Runvil prompt

Suppose the page has a **Check my explanation** button. The author wants one sentence of feedback under the exercise. The click handler can call `await teachpad.runPrompt("review_draft", { explanation, activityId })` and display the returned text in the page. The author decides when to call the prompt, which arguments to supply and what to do with the result.

The proposed endpoint is a request and reply over the lesson WebSocket. Here is the request behind that TypeScript call.

```json
{
  "type": "prompt.run",
  "requestId": "r17",
  "prompt": "review_draft",
  "args": { "explanation": "My draft.", "activityId": "G15" }
}
```

The Host resolves the name against the active lesson's declared prompts, checks the arguments and starts a bounded Runvil run of `prompts/feedback.md`. Only the arguments and resources authorized for this run are available to it. The Host keeps the model credentials and controls the tools. The page cannot submit arbitrary prompt source or a path on the student's machine.

```json
{
  "type": "prompt.result",
  "requestId": "r17",
  "text": "Which observation supports your conclusion?"
}
```

The SDK matches the reply to the pending call. A failed or cancelled run returns a corresponding error with the same request ID. TeachPad records the run and its result separately from the tutor conversation. The website reports whether it showed the feedback, so the gate can distinguish help generated from help received.

This endpoint is general. A lesson could use it to critique a draft, classify a mistake or generate a practice case. A call neither adds a chat turn nor changes milestone access. Even a prompt that returns the word “pass” has only returned text to its caller.

### Gate evaluation with a Runvil prompt

A gate is a good fit for a short, structured Runvil pipeline. The lesson author supplies a Markdown prompt. A reference kit can turn a plain rubric into a complete prompt, while a specialist kit can write the Runvil prompt directly. Both can use the same inputs and result format.

TeachPad starts a separate run through the Runvil Harness with the author's prompt, the progress file and access to the snapshot's artifacts. The prompt can read the evidence, call a model, compare criteria and return a verdict. For an objective exercise it can decide directly from the reported results. The author chooses the method. TeachPad need not embed a universal number of correct answers, a fixed help ladder or a rule for judging essays.

Runvil's [section-local tools](https://github.com/cppalliance/runvil-core/blob/master/docs/engine/tools.md) let the prompt define an ad hoc tool and require an accepted call to finish a model loop. A tool such as `submit_decision` could collect the verdict, evidence references and a short explanation. The prompt returns the result as JSON text. The tool has no power to unlock a page.

```json
{
  "decision": "more_evidence",
  "evidence": ["Q12", "E13", "H14", "G15", "E16"],
  "reason": "The student explained the idea correctly after a hint.",
  "next": "Ask for an unaided explanation on a fresh task."
}
```

### What opens the gate

TeachPad checks that the result belongs to the current student, lesson revision, milestone and evidence snapshot. It validates the result shape and references, records the decision and applies it once.

| Result | What TeachPad does |
| --- | --- |
| `pass` | Open the gate and offer Continue. Record the student's transition separately. |
| `more_evidence` | Keep the milestone open for work. Give the tutor and student an actionable next step. |
| Evaluation unavailable, malformed or stale | Preserve the work and allow another evaluation. Record a technical problem separately from student performance. |

If the student submits a new explanation while the evaluator is reading the old one, the old decision belongs to the old snapshot. Evaluate the updated work before advancing. On resume, use the recorded decision for unchanged evidence. Repeated clicks should never give the student a succession of fresh guesses from a model.

Passing today's gate and retaining the skill a week later are separate observations.

## Learning from completed runs

Make it possible to export a transcript with its supporting artifacts and upload it for analysis. Keep that choice separate from taking the lesson. Let the student or organization review what will leave the device, remove identifying material and choose whether to include raw work. An essay or source file can identify someone even after their name has been removed.

An author should be able to ask which distractors predicted later difficulties, which hints helped, how often the gate disagreed with expert review and whether students later completed a fresh task unaided. Compare runs by lesson revision, exercise variant, assistance and evaluator version. A rise in pass rates could come from an easier question or a more permissive prompt.

The [adaptive learning research](adaptive-learning-research.md#appendix-b-what-to-log-in-the-run-record-from-the-first-session-and-what-to-measure-from-it) suggests useful measures for the first authoring kit. Its proposed check banks, delayed checks and rules for struggling students can ship as reusable policies. Other domains can experiment with their own. Evaluate model-based gates against examples marked by people, including borderline cases and students who reached the right answer for the wrong reason.

## What belongs in an authoring kit

An author could start with an empty directory, write a site and prompts, and create a ZIP. A kit should earn its place by making that work easier.

- **Presentation.** A family of lessons can share a skin, HTML templates, accessible controls and components for diagrams or exercises. An author can use Jinja to generate pages at build time.
- **Teaching.** Provide question banks, selection algorithms, examples of useful feedback, tutor notes, gate prompts and conventions for describing student work.
- **Production.** Use AI for interviews, research, writing, illustration, layout and code generation. Keep the source material, review workflow and build dependencies in the author's project. Publish the files the lesson needs.
- **Testing.** Preview the lesson, inspect the events a widget reports, save and restore a run, inspect the resulting progress file and test gates against representative student work. Validate the archive before publishing it.

Publish the interface, sample packs and compatibility tests alongside the reference kit. A third-party kit should be able to pass those tests without depending on the reference kit. The useful test of independence is whether someone can build a lesson with a new kind of activity and run it in an unchanged copy of TeachPad.

## Boundaries to settle before implementation

The [current app](../ARCHITECTURE.md) supports both packaged websites with their own scoring and a local script renderer with host-scored quizzes. The [original vision](../vision.md) describes a single tutor prompt. This proposal keeps the student record, host controls and gate enforcement in TeachPad and separates the live tutor from the evaluator.

Three early design tests would tell us whether the proposed boundary works.

1. **Run a real website inside the reader.** Isolate its origin and storage from the app and other lessons. Expose only the lesson bridge. Check archive paths and resource limits, restrict external access, and test navigation around a closed gate. Apply explicit tool and resource limits to author-supplied Runvil prompts as well.
2. **Reconstruct one student's experience.** Close the app halfway through an exercise, resume the same variant and reproduce the progress file from the record. Have a second person inspect the transcript and explain why the gate opened.
3. **Try a second domain and an independent builder.** Use the same interface for a working circuit, a written explanation or a programming task. Find out which parts of the first kit accidentally became assumptions in the app.

The exact bridge messages, artifact formats, isolation mechanism and limits on model calls remain open. The examples above are a way to test those decisions before freezing a file format.
