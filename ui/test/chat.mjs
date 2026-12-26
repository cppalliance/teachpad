// The tutor side, drawn from frames and compared with the chat design.
import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { boot, studentFrames } from "./helpers/boot.mjs";
import { connectPack } from "./helpers/pack.mjs";
import { chatFrame, designDocument, pageFrame } from "./helpers/frames.mjs";
import { findHtmlProblems } from "./helpers/html-rules.mjs";
import { skeleton } from "./helpers/skeleton.mjs";

const DESIGN = "chat-panel.html";
// The time on the design's time line, on the day the tests pretend it is.
const AT = new Date(2026, 10, 21, 9, 41).getTime();
const NOW = new Date(2026, 10, 21, 14, 5).getTime();
const MINUTE = 60 * 1000;

const tutor = (text, at = AT) => ({ kind: "assistant", text, at });
const student = (text, at = AT) => ({ kind: "user", text, at });
const notice = (text, at = AT) => ({ kind: "notice", text, at });

/** Finds a labeled sample of the chat design by the text of its label. */
function stage(design, label) {
  const found = [...design.querySelectorAll(".spec")].find(
    (spec) => spec.querySelector(".label").textContent === label,
  );
  assert.ok(found, `the design has a sample labeled ${label}`);
  return found.querySelector(".stage");
}

/** The design's live panel without the ids its own script looks up. */
function livePanel(design) {
  const panel = design.querySelector("aside.panel").cloneNode(true);
  for (const marked of panel.querySelectorAll(
    "#messages, #composer, #mic, #send",
  )) {
    marked.removeAttribute("id");
  }
  return panel;
}

describe("the chat panel", () => {
  let app;

  afterEach(() => {
    app?.close();
    mock.timers.reset();
  });

  /** Boots the app on the pretend day and delivers the frames. */
  async function draw(...frames) {
    mock.timers.enable({
      apis: ["Date", "setTimeout", "setInterval"],
      now: NOW,
    });
    app = await boot();
    for (const frame of frames) {
      app.deliver(frame);
    }
    return app.document.querySelector("aside.tutor");
  }

  it("draws the live panel of the design file", async () => {
    const design = await designDocument(DESIGN);
    const panel = await draw(
      pageFrame(1, 1, { chapter_number: 3, section_number: "3.2" }),
      chatFrame({
        entries: [
          tutor("Read this section, then try the quiz."),
          student("Can I get a hint before I try again?"),
          tutor("Yes. Tell me which part feels tricky."),
        ],
        suggestions: ["Take the quiz", "Explain this page", "Show an example"],
      }),
    );

    // The app's panel is also the chat pane, which the design shows alone.
    const drawn = panel.cloneNode(true);
    drawn.classList.remove("tutor");
    assert.equal(skeleton(drawn), skeleton(livePanel(design)));
    assert.deepEqual(findHtmlProblems(app.document), []);
  });

  it("draws runs, tails, paragraphs and code as the labeled samples have them", async () => {
    const design = await designDocument(DESIGN);
    const panel = await draw(
      chatFrame({
        entries: [
          tutor("Nice work on the quiz."),
          tutor("Ready for section 3.3 when you are."),
          student("Can you explain the example?"),
          tutor("`x` stands for the input.\n\nWhat happens if you change it?"),
          student("Thanks."),
          tutor("Yes. Tell me which part feels tricky."),
        ],
      }),
    );
    const [run, out, code, , last] = panel.querySelectorAll(".msg");
    const only = (label) => stage(design, label).querySelector(".msg");

    assert.equal(
      skeleton(run),
      skeleton(only(".bubble.in (run of two, tail on last)")),
    );
    assert.equal(skeleton(out), skeleton(only(".bubble.out")));
    assert.equal(
      skeleton(code),
      skeleton(only(".bubble.in (paragraphs and inline code)")),
    );
    // The icon row sits under the newest tutor message alone.
    assert.equal(skeleton(last), skeleton(only(".actions (default)")));
    assert.equal(panel.querySelectorAll(".actions").length, 1);
  });

  it("draws a time line before the first message and after a 15 minute gap, and a notice", async () => {
    const design = await designDocument(DESIGN);
    const panel = await draw(
      chatFrame({
        entries: [
          notice("**Milestone 2 unlocked** - Section 2.2 is ready"),
          tutor("One.", AT + 14 * MINUTE),
          tutor("Two.", AT + 29 * MINUTE),
          tutor("Three.", AT + 29 * MINUTE),
        ],
      }),
    );
    const log = panel.querySelector(".messages");
    const lines = [...log.querySelectorAll("time.stamp")].map(
      (line) => line.textContent,
    );

    assert.deepEqual(lines, ["Today 9:41 AM", "Today 10:10 AM"]);
    const [stamp, milestone] = log.children;
    const designed = stage(design, ".stamp and .notice");
    assert.equal(skeleton(stamp), skeleton(designed.querySelector(".stamp")));
    assert.equal(
      skeleton(milestone),
      skeleton(designed.querySelector(".notice")),
    );
    // The gap broke the run, so each side of it has a tail of its own.
    assert.equal(log.querySelectorAll(".bubble.tail").length, 2);
  });

  it("names the day of a message from another day", async () => {
    const dayBefore = new Date(2026, 10, 20, 16, 5).getTime();
    const panel = await draw(
      chatFrame({ entries: [tutor("Earlier.", dayBefore)] }),
    );
    assert.equal(
      panel.querySelector("time.stamp").textContent,
      "Nov 20 4:05 PM",
    );
  });

  it("shows the typing dots and locks the composer while the tutor replies", async () => {
    const design = await designDocument(DESIGN);
    const entries = [student("Can I try again?")];
    const panel = await draw(chatFrame({ state: "working", entries }));
    const typing = panel.querySelector(".messages").lastElementChild;

    assert.equal(
      skeleton(typing),
      skeleton(stage(design, ".typing").querySelector(".msg")),
    );
    assert.equal(
      skeleton(panel.querySelector(".composer")),
      skeleton(
        composerOf(stage(design, ".composer.disabled (tutor is replying)")),
      ),
    );

    // The reply takes the place of the dots, and the composer opens again.
    app.deliver(
      chatFrame({ entries: [...entries, tutor("So the list is final.")] }),
    );
    assert.equal(panel.querySelector(".typing"), null);
    assert.equal(panel.querySelector(".composer").className, "composer");
    assert.equal(panel.querySelector(".field-area").disabled, false);
  });

  it("streams Markdown into one bubble and copies only the complete reply", async () => {
    const entries = [student("How many?")];
    const panel = await draw(chatFrame({ state: "working", entries }));
    const stream = (preview) =>
      app.deliver(chatFrame({ state: "streaming", entries, preview }));
    stream("Two ");
    assert.equal(panel.querySelector(".typing"), null);
    const bubble = panel.querySelector(".bubble.in");
    assert.equal(bubble.textContent.trim(), "Two");
    stream("Two **pairs**");
    assert.equal(panel.querySelector(".bubble.in"), bubble);
    assert.equal(bubble.querySelector("strong").textContent, "pairs");
    assert.equal(panel.querySelector(".actions"), null);
    assert.equal(panel.querySelector("#draft").disabled, true);
    const final = "Two **pairs** make four.";
    app.deliver(chatFrame({ entries: [...entries, tutor(final)] }));
    assert.equal(panel.querySelectorAll(".bubble.in").length, 1);
    assert.equal(panel.querySelector(".bubble.in"), bubble);
    assert.equal(bubble.textContent.trim(), "Two pairs make four.");
    panel.querySelector('[data-act="copy"]').click();
    assert.deepEqual(app.clipboard.texts, [final]);
    assert.equal(panel.querySelector("#draft").disabled, false);
  });

  it("discards an interrupted preview and respects a reader scrolling up", async () => {
    const entries = [student("Why?")];
    const panel = await draw(
      chatFrame({ state: "streaming", entries, preview: "Partial" }),
    );
    const log = panel.querySelector(".messages");
    Object.defineProperty(log, "scrollHeight", { value: 1500 });
    log.scrollTop = 100;
    app.deliver(
      chatFrame({ state: "streaming", entries, preview: "Partial text" }),
    );
    assert.equal(log.scrollTop, 100);
    app.deliver(
      chatFrame({
        state: "unavailable",
        entries: [...entries, notice("Try again")],
      }),
    );
    assert.equal(panel.querySelector(".bubble.in"), null);
    assert.match(log.textContent, /Try again/);
  });

  it("tracks the tutor stream, failure and reconnect in the app footer", async () => {
    await draw();
    const status = app.document.querySelector(".app > .tutor-status");
    assert.equal(status.dataset.state, "connecting");
    for (const state of [
      "working",
      "streaming",
      "unavailable",
      "awaiting_input",
    ]) {
      app.deliver(chatFrame({ state }));
      assert.equal(status.dataset.state, state);
      assert.equal(
        app.document.querySelector("#draft").disabled,
        ["working", "streaming"].includes(state),
      );
    }
    assert.match(status.textContent, /Hydrogen · Ready/);
    app.socket.drop();
    assert.equal(status.dataset.state, "offline");
    mock.timers.tick(500);
    app.deliver(chatFrame());
    assert.equal(status.dataset.state, "awaiting_input");
  });

  it("draws only the new entries of a longer chat", async () => {
    const first = tutor("One.");
    const panel = await draw(chatFrame({ entries: [first] }));
    const kept = panel.querySelector(".bubble");

    app.deliver(chatFrame({ entries: [first, tutor("Two.")] }));

    const bubbles = [...panel.querySelectorAll(".bubble")];
    assert.equal(bubbles[0], kept);
    assert.deepEqual(
      bubbles.map((bubble) => bubble.className),
      ["bubble in", "bubble in tail"],
    );
    // The icon row stays last in the run, under the newest bubble.
    assert.equal(
      panel.querySelector(".msg").lastElementChild.className,
      "actions",
    );
  });

  it("starts over when the server holds another chat", async () => {
    const panel = await draw(
      chatFrame({ entries: [tutor("One."), tutor("Two.")] }),
    );
    app.deliver(chatFrame({ entries: [tutor("Another lesson.")] }));
    const texts = [...panel.querySelectorAll(".bubble")].map(
      (bubble) => bubble.textContent,
    );
    assert.deepEqual(texts, ["Another lesson."]);
  });

  describe("the composer", () => {
    it("matches the design when empty, with text, and while recording", async () => {
      const design = await designDocument(DESIGN);
      const panel = await draw(chatFrame());
      const composer = panel.querySelector(".composer");
      const field = composer.querySelector(".field-area");
      const look = (label) => skeleton(composerOf(stage(design, label)));

      assert.equal(skeleton(composer), look(".composer (empty, send dimmed)"));

      type(field, "Can I try again?");
      assert.equal(skeleton(composer), look(".composer (typing, send ready)"));

      type(field, "");
      const mic = microphone(app.window);
      composer.querySelector(".mic").click();
      await settle();
      mic.event({
        type: "hypothesis",
        revision: 1,
        stable: "Can I ",
        tentative: "try again please",
      });
      assert.equal(
        app.document.querySelector(".tutor-status").dataset.state,
        "recording",
      );
      assert.equal(skeleton(composer), look(".composer.recording"));
      assert.equal(
        composer.querySelector(".mic use").getAttribute("href"),
        "#i-stop",
      );

      composer.querySelector(".mic").click();
      await settle();
      assert.equal(mic.stopped, 1);
      assert.equal(skeleton(composer), look(".composer (empty, send dimmed)"));
      assert.equal(
        composer.querySelector(".mic use").getAttribute("href"),
        "#i-mic",
      );
    });

    it("revises only the selected passage and keeps the caret after the final words", async () => {
      const panel = await draw(chatFrame());
      const mic = microphone(app.window, "the answer");
      const field = panel.querySelector("#draft");
      type(field, "Explain this please.");
      field.setSelectionRange(8, 12);
      panel.querySelector(".mic").click();
      await settle();
      const status = app.document.querySelector(".tutor-status");
      const wave = status.querySelector(".mic-wave");
      assert.equal(wave.nextElementSibling, status.lastElementChild);
      assert.ok(status.lastElementChild.classList.contains("activity-led"));
      const path = wave.querySelector("path");
      const quiet = path.getAttribute("d");
      mic.emit(new Int16Array([16384, -16384]).buffer);
      assert.notEqual(path.getAttribute("d"), quiet);
      assert.equal(panel.querySelector(".composer svg.mic-wave"), null);
      const show = (revision, stable, tentative) =>
        mic.event({ type: "hypothesis", revision, stable, tentative });
      const preview = panel.querySelector(".live-draft");
      show(1, "my", " idea next");
      assert.equal(preview.textContent, "Explain my idea please.");
      assert.equal(preview.querySelector(".tentative").textContent, " idea");
      assert.equal(preview.hidden, false);
      assert.equal(field.readOnly, true);
      show(3, "the", " reason why");
      show(2, "stale", " guess");
      assert.equal(preview.textContent, "Explain the reason please.");
      panel.querySelector(".mic").click();
      await settle();
      assert.equal(field.value, "Explain the answer please.");
      assert.equal(field.selectionStart, 18);
      assert.equal(field.readOnly, false);
      assert.equal(preview.hidden, true);
      assert.deepEqual(app.sent(), []);
    });

    it("keeps a typed draft on cancellation even after a preview", async () => {
      const panel = await draw(chatFrame());
      const mic = microphone(app.window, "too late");
      const field = panel.querySelector("#draft");
      type(field, "typed");
      panel.querySelector(".mic").click();
      await settle();
      mic.event({
        type: "hypothesis",
        revision: 1,
        stable: "one",
        tentative: " two three",
      });
      assert.equal(
        panel.querySelector(".live-draft").textContent,
        "typed one two",
      );
      panel.querySelector(".send").click();
      panel.querySelector(".mic").click();
      await settle();
      assert.equal(field.value, "typed");
      assert.equal(field.hidden, false);
      assert.equal(field.readOnly, false);
      assert.deepEqual(app.sent(), []);
    });

    it("uses Enter for Send and leaves Shift+Enter for a new line", async () => {
      const panel = await draw(chatFrame());
      const field = panel.querySelector("#draft");
      type(field, "line one\nline two");
      const enter = (shiftKey) =>
        field.dispatchEvent(
          new app.window.KeyboardEvent("keydown", {
            key: "Enter",
            shiftKey,
            cancelable: true,
          }),
        );
      assert.equal(enter(true), true);
      assert.deepEqual(app.sent(), []);
      assert.equal(enter(false), false);
      assert.deepEqual(app.sent(), [
        { type: "say", text: "line one\nline two" },
      ]);
    });

    it("stops the mic, flushes mono PCM and keeps the transcript in the draft", async () => {
      const panel = await draw(chatFrame());
      const mic = microphone(app.window, "my question");
      const field = panel.querySelector("#draft");
      type(field, "Here is");
      panel.querySelector(".mic").click();
      await settle();
      panel.querySelector(".mic").click();
      await settle();
      assert.equal(mic.stopped, 1);
      assert.equal(mic.url, "/speech/live");
      assert.equal(mic.module, "/microphone.js");
      assert.equal(mic.rate, 24000);
      assert.deepEqual(mic.frames, [new Int16Array([42]).buffer, "commit"]);
      assert.equal(field.value, "Here is my question");
      assert.deepEqual(app.sent(), []);
      assert.equal(panel.querySelector(".send").disabled, false);
    });

    it("sends once after the recorder's last chunk and final transcript arrive", async () => {
      const panel = await draw(chatFrame());
      const transcript = Promise.withResolvers();
      const mic = microphone(app.window, transcript.promise);
      const send = panel.querySelector(".send");
      const field = panel.querySelector("#draft");
      type(field, "Explain");
      panel.querySelector(".mic").click();
      await settle();
      const status = app.document.querySelector(".tutor-status");
      assert.equal(status.textContent, "Recording…");
      mic.emit(new Int16Array([1]).buffer);
      mic.event({
        type: "hypothesis",
        revision: 1,
        stable: "only a preview",
        tentative: "",
      });
      send.click();
      assert.equal(send.disabled, true);
      panel.querySelector(".composer").requestSubmit();
      await settle();
      assert.equal(mic.stopped, 1);
      assert.deepEqual(mic.frames, [
        new Int16Array([1]).buffer,
        new Int16Array([42]).buffer,
        "commit",
      ]);
      assert.equal(status.dataset.state, "transcribing");
      assert.equal(status.textContent, "Recording…");
      assert.equal(mic.url, "/speech/live");
      assert.deepEqual(app.sent(), []);
      assert.equal(field.value, "Explain");
      transcript.resolve("the last example");
      await settle();
      assert.deepEqual(app.sent(), [
        { type: "say", text: "Explain the last example" },
      ]);
      assert.equal(field.value, "");
    });

    it("captures the page at Send even when the transcript finishes on a later page", async (t) => {
      app = await boot({ lesson: true });
      const update = connectPack(app, t);
      const first = {
        id: "one",
        number: 1,
        title: "Snow",
        system: "",
        user: "",
      };
      const second = { ...first, id: "two", number: 2, title: "Sand" };
      await update(first);
      const transcript = Promise.withResolvers();
      microphone(app.window, transcript.promise);
      app.document.querySelector(".mic").click();
      await settle();
      app.document.querySelector(".send").click();
      await update(second);
      transcript.resolve("Snow is white");
      await settle();
      type(app.document.querySelector("#draft"), "Sand is yellow");
      app.document.querySelector(".send").click();
      assert.deepEqual(app.sent(), [
        { type: "say", text: "Snow is white", page: first },
        { type: "say", text: "Sand is yellow", page: second },
      ]);
    });

    it("can send a recording from an empty draft", async () => {
      const panel = await draw(chatFrame());
      microphone(app.window, "Why?");
      panel.querySelector(".mic").click();
      await settle();
      panel.querySelector(".send").click();
      await settle();
      assert.deepEqual(app.sent(), [{ type: "say", text: "Why?" }]);
    });

    for (const outcome of ["silence", "failure", "cancel", "disconnect"]) {
      it(`keeps the draft and sends nothing on ${outcome} after Send`, async () => {
        const panel = await draw(chatFrame());
        const transcript = Promise.withResolvers();
        const mic = microphone(app.window, transcript.promise);
        const field = panel.querySelector("#draft");
        type(field, "Keep this");
        panel.querySelector(".mic").click();
        await settle();
        panel.querySelector(".send").click();
        await settle();
        assert.equal(mic.url, "/speech/live");
        if (outcome === "cancel") panel.querySelector(".mic").click();
        if (outcome === "disconnect") app.socket.drop();
        if (outcome === "failure")
          transcript.reject(new Error("Decode failed"));
        else transcript.resolve(outcome === "silence" ? " " : "late result");
        await settle();
        assert.equal(field.value, "Keep this");
        assert.deepEqual(app.sent(), []);
      });
    }

    it("recovers from a denied microphone and cancels recording on disconnect", async () => {
      const panel = await draw(chatFrame());
      const field = panel.querySelector("#draft");
      type(field, "Keep this");
      const mic = microphone(app.window, "discard");
      const media = app.window.navigator.mediaDevices;
      const grant = media.getUserMedia;
      media.getUserMedia = async () => {
        throw new Error("Denied");
      };
      panel.querySelector(".mic").click();
      await settle();
      assert.equal(
        app.document.querySelector(".tutor-status").dataset.state,
        "micError",
      );
      assert.equal(field.disabled, false);
      media.getUserMedia = grant;
      panel.querySelector(".mic").click();
      await settle();
      app.socket.drop();
      await settle();
      assert.equal(mic.stopped, 1);
      assert.deepEqual(mic.frames, []);
      assert.equal(field.value, "Keep this");
    });

    it("releases a late permission grant without recording after cancellation", async () => {
      const panel = await draw(chatFrame());
      const mic = microphone(app.window);
      const button = panel.querySelector(".mic");
      const permission = Promise.withResolvers();
      const media = app.window.navigator.mediaDevices;
      const stream = await media.getUserMedia();
      media.getUserMedia = () => permission.promise;
      button.click();
      await settle();
      button.click();
      permission.resolve(stream);
      await settle();
      assert.equal(mic.stopped, 1);
      assert.deepEqual(mic.frames, []);
      assert.equal(panel.querySelector("#draft").disabled, false);
    });

    it("stops at two minutes and preserves the draft on a failed transcription", async () => {
      const panel = await draw(chatFrame());
      const failed = Promise.withResolvers();
      const mic = microphone(app.window, failed.promise);
      type(panel.querySelector("#draft"), "Keep my words");
      panel.querySelector(".mic").click();
      await settle();
      mock.timers.tick(120000);
      failed.resolve(null);
      await settle();
      assert.equal(mic.stopped, 1);
      assert.equal(panel.querySelector("#draft").value, "Keep my words");
      assert.equal(
        app.document.querySelector(".tutor-status").dataset.state,
        "speechError",
      );
    });

    it("sends the fixture's frame on Send and on Enter, and clears the edit box", async () => {
      const fixture = await studentFrames();
      const panel = await draw(chatFrame());
      const composer = panel.querySelector(".composer");
      const field = composer.querySelector(".field-area");

      type(field, ` ${fixture.say.text} `);
      composer.querySelector(".send").click();
      assert.equal(field.value, "");
      assert.equal(composer.querySelector(".send").disabled, true);

      type(field, fixture.say.text);
      composer.requestSubmit();
      composer.requestSubmit();

      assert.deepEqual(app.sent(), [fixture.say, fixture.say]);
    });
  });

  it("sends a chip's text as a message from the student", async () => {
    const design = await designDocument(DESIGN);
    const fixture = await studentFrames();
    const panel = await draw(
      chatFrame({
        suggestions: ["Take the quiz", fixture.say.text, "Show an example"],
      }),
    );
    const chips = panel.querySelector(".chips");
    const designed = stage(design, ".chip")
      .querySelector(".chips")
      .cloneNode(true);
    designed.children[1].textContent = fixture.say.text;
    assert.equal(skeleton(chips), skeleton(designed));

    chips.children[1].click();
    assert.deepEqual(app.sent(), [fixture.say]);

    app.deliver(chatFrame());
    assert.equal(chips.hidden, true);
  });

  describe("the icon row", () => {
    const REPLY = "Yes. Tell me which part feels tricky.";

    it("sends the fixture's frame on Regenerate", async () => {
      const fixture = await studentFrames();
      const panel = await draw(chatFrame({ entries: [tutor(REPLY)] }));
      panel.querySelector('[data-act="regen"]').click();
      assert.deepEqual(app.sent(), [fixture.regenerate]);
    });

    it("copies the newest reply and turns the button green for a moment", async () => {
      const design = await designDocument(DESIGN);
      const panel = await draw(
        chatFrame({
          entries: [tutor("An earlier reply."), student("Why?"), tutor(REPLY)],
        }),
      );
      const row = panel.querySelector(".actions");

      row.querySelector('[data-act="copy"]').click();
      await Promise.resolve();

      assert.deepEqual(app.clipboard.texts, [REPLY]);
      const copied = stage(design, ".actions (copied)").querySelector(
        ".actions",
      );
      assert.equal(skeleton(row), skeleton(copied));
      mock.timers.tick(1200);
      assert.equal(row.querySelector(".done"), null);
    });

    it("shows the read-aloud look for a moment", async () => {
      const design = await designDocument(DESIGN);
      const panel = await draw(chatFrame({ entries: [tutor(REPLY)] }));
      const row = panel.querySelector(".actions");

      row.querySelector('[data-act="speak"]').click();

      const speaking = stage(design, ".actions (speaking)").querySelector(
        ".actions",
      );
      assert.equal(skeleton(row), skeleton(speaking));
      mock.timers.tick(3000);
      assert.equal(
        row.querySelector('[data-act="speak"]').getAttribute("aria-pressed"),
        "false",
      );
    });
  });
});

/** Types into a field the way a student does. */
function type(field, text) {
  field.value = text;
  field.dispatchEvent(
    new field.ownerDocument.defaultView.Event("input", { bubbles: true }),
  );
}

/** The composer of a labeled sample of the chat design. */
function composerOf(sampleStage) {
  return sampleStage.querySelector(".composer");
}

function settle() {
  return new Promise((resolve) => setImmediate(resolve));
}

/** Stand in for the device, audio graph and private speech socket.
 * @param {Window} window
 * @param {string | Promise<string>} text
 */
function microphone(window, text = "") {
  const mic = { stopped: 0, frames: [] };
  window.navigator.mediaDevices = {
    async getUserMedia() {
      return {
        getTracks: () => [{ addEventListener() {}, stop: () => mic.stopped++ }],
      };
    },
  };
  window.WebSocket = class extends window.EventTarget {
    readyState = 1;
    bufferedAmount = 0;
    constructor(url) {
      super();
      mic.url = url;
      mic.event = (event) =>
        this.dispatchEvent(
          new window.MessageEvent("message", { data: JSON.stringify(event) }),
        );
      queueMicrotask(() => mic.event({ type: "ready" }));
    }
    send(data) {
      mic.frames.push(data);
      if (data === "commit") {
        void Promise.resolve(text).then(
          (value) => mic.event({ type: "final", text: value }),
          () => mic.event({ type: "error" }),
        );
      }
    }
    close() {
      this.readyState = 3;
    }
  };
  window.AudioContext = class {
    constructor({ sampleRate }) {
      mic.rate = sampleRate;
    }
    audioWorklet = {
      async addModule(url) {
        mic.module = url;
      },
    };
    createMediaStreamSource() {
      return { connect() {} };
    }
    async resume() {}
    async close() {}
  };
  window.AudioWorkletNode = class extends window.EventTarget {
    constructor() {
      super();
      const port = new window.EventTarget();
      mic.emit = (data) =>
        port.dispatchEvent(new window.MessageEvent("message", { data }));
      port.start = () => {};
      port.close = () => {};
      port.postMessage = () =>
        queueMicrotask(() => {
          mic.emit(new Int16Array([42]).buffer);
          mic.emit("flushed");
        });
      this.port = port;
    }
    connect() {}
    disconnect() {}
  };
  return mic;
}
