// The app shell: two panes, one socket, and frames that pass a schema
// before any view sees them.
import assert from "node:assert/strict";
import { afterEach, describe, it, mock } from "node:test";
import { boot } from "./helpers/boot.mjs";
import { chatFrame, pageFrame } from "./helpers/frames.mjs";
import { findHtmlProblems } from "./helpers/html-rules.mjs";

describe("the app shell", () => {
  let app;

  afterEach(() => {
    app?.close();
    mock.timers.reset();
    mock.restoreAll();
  });

  it("builds both panes, then opens one socket on the server it came from", async () => {
    app = await boot();
    const { document } = app;

    assert.ok(document.querySelector("main.textbook > .viewport"));
    const panel = document.querySelector("aside.tutor.panel");
    assert.equal(panel.getAttribute("aria-label"), "Tutor chat");
    assert.equal(panel.querySelector("h2.who-name").textContent, "Tutor");
    assert.deepEqual(
      app.sockets.map((socket) => socket.url),
      ["ws://127.0.0.1:7910/ws"],
    );
  });

  it("keeps the packed lesson isolated and the tutor alongside it", async () => {
    app = await boot({ lesson: true });
    const frame = app.document.querySelector("main.textbook iframe");
    assert.equal(
      frame.getAttribute("sandbox"),
      "allow-scripts allow-downloads",
    );
    assert.equal(frame.getAttribute("src"), "/lesson");
    const home = app.document.querySelector(".page-end a");
    assert.equal(home.getAttribute("href"), "/home");
    assert.equal(home.textContent, "Home");
    assert.ok(app.document.querySelector("aside.tutor.panel"));
    app.deliver(pageFrame(1, 1));
    assert.equal(app.document.querySelector("main.textbook iframe"), frame);
    assert.equal(app.document.querySelector("main.textbook pre"), null);
    let port;
    frame.contentWindow.postMessage = (start, origin, ports) => {
      assert.equal(start.type, "teachpad:start");
      [port] = ports;
    };
    frame.dispatchEvent(new app.window.Event("load"));
    try {
      const next = app.document.querySelector("nav .continue");
      assert.ok(next.disabled);
      const enabled = new Promise((resolve) => {
        const observer = new app.window.MutationObserver(() => {
          observer.disconnect();
          resolve();
        });
        observer.observe(next, { attributeFilter: ["disabled"] });
      });
      port.postMessage(
        {
          previous: false,
          next: true,
          place: "Current section",
          checkpoint: "1.0",
        },
        [],
      );
      await enabled;
      assert.equal(
        app.window.sessionStorage.getItem("teachpad:checkpoint"),
        "1.0",
      );
      assert.ok(!next.disabled);
      const signal = new Promise((resolve) => {
        port.addEventListener("message", (event) => resolve(event.data), {
          once: true,
        });
        port.start();
      });
      next.click();
      assert.equal(await signal, "next");
    } finally {
      port.close();
    }
  });

  it("follows the HTML rules before its first page arrives", async () => {
    app = await boot();
    assert.deepEqual(findHtmlProblems(app.document), []);
    // One heading is exposed, so a screen reader has a title to read.
    assert.equal(app.document.querySelector("h1").textContent, "TeachPad");
  });

  it("accepts a page and a chat frame", async () => {
    app = await boot();
    app.deliver(pageFrame(1, 1));
    app.deliver(chatFrame());

    assert.deepEqual(app.warnings, []);
    assert.deepEqual(findHtmlProblems(app.document), []);
  });

  it("drops a frame that fails its schema, with one warning that names the field", async () => {
    app = await boot();
    const { page_count: _, ...withoutCount } = pageFrame(1, 1);
    const wrongState = {
      type: "chat",
      state: "asleep",
      suggestions: [],
      entries: [],
    };
    const extraField = {
      type: "chat",
      state: "working",
      suggestions: [],
      entries: [],
      mood: 1,
    };

    app.deliver(withoutCount);
    app.deliver(wrongState);
    app.deliver(extraField);
    app.socket.deliverText("this is not JSON");
    app.deliver({ type: "shout" });

    assert.equal(app.warnings.length, 5);
    assert.match(
      app.warnings[0],
      /^a frame from the server was dropped: page_count: /,
    );
    assert.match(app.warnings[1], /dropped: state: /);
    assert.match(app.warnings[2], /dropped: frame: .*mood/);
    assert.match(app.warnings[3], /dropped: the message is not JSON$/);
    assert.match(app.warnings[4], /dropped: type: /);
  });

  it("stops flapping and offers a manual retry without sending or losing the draft", async () => {
    app = await boot();
    mock.timers.enable({ apis: ["setTimeout"] });
    mock.method(Math, "random", () => 0);
    const draft = app.document.querySelector("#draft");
    draft.value = "Unsent";
    app.socket.drop();
    mock.timers.tick(124);
    assert.equal(app.sockets.length, 1);
    mock.timers.tick(1);
    assert.equal(app.sockets.length, 2);
    for (let attempt = 0; attempt < 40; attempt += 1) {
      app.socket.deliverText("invalid");
      app.socket.drop();
      mock.timers.tick(5000);
      if (app.document.querySelector('[role="status"] button')) break;
    }
    const count = app.sockets.length;
    mock.timers.tick(60000);
    assert.equal(app.sockets.length, count);
    app.document.querySelector('[role="status"] button').click();
    assert.equal(app.sockets.length, count + 1);
    app.deliver(chatFrame());
    assert.equal(app.document.querySelector('.chips[role="status"]'), null);
    assert.equal(draft.value, "Unsent");
    assert.deepEqual(app.socket.sent, []);
  });

  it("opens the socket again after a wait that doubles, and resets once a frame arrives", async () => {
    app = await boot();
    mock.method(Math, "random", () => 0.9999);
    mock.timers.enable({ apis: ["setTimeout"] });

    app.socket.drop();
    mock.timers.tick(249);
    assert.equal(app.sockets.length, 1);
    mock.timers.tick(1);
    assert.equal(app.sockets.length, 2);

    // No frame arrived on the second socket, so the next wait is longer.
    app.socket.drop();
    mock.timers.tick(499);
    assert.equal(app.sockets.length, 2);
    mock.timers.tick(1);
    assert.equal(app.sockets.length, 3);

    app.deliver(chatFrame());
    app.socket.drop();
    mock.timers.tick(250);
    assert.equal(app.sockets.length, 4);
  });
});
