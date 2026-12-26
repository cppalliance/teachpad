import assert from "node:assert/strict";
import { afterEach, it, mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { boot } from "./helpers/boot.mjs";
import { findHtmlProblems } from "./helpers/html-rules.mjs";

const lesson = {
  id: "example",
  title: "Woven light",
  author: "M. Gray",
  summary: "Learn to read an image.",
  estimatedMinutes: 110,
  level: "Beginner",
  style: "serif",
  accent: "#bb3300",
  cover: "cover.jpg",
  archive: "sample.teachpad",
  sha256: "a".repeat(64),
  bytes: 1254,
};
const address = "http://127.0.0.1:7910";
let app;
afterEach(() => {
  app?.close();
  mock.restoreAll();
});

async function home(request) {
  const calls = mock.method(globalThis, "fetch", request);
  app = await boot({ home: true, address: address + "/home" });
  await setImmediate();
  return { document: app.document, calls };
}

it("shows only the library with a pending catalog request, then a full lesson card", async () => {
  const { promise, resolve } = Promise.withResolvers();
  const { document, calls } = await home(() => promise);
  assert.deepEqual(app.sockets, []);
  assert.equal(document.querySelector("aside, iframe, .page-end"), null);
  assert.equal(
    document.querySelector('[role="status"]').textContent,
    "Syncing lessons…",
  );
  assert.equal(calls.mock.calls[0].arguments[0], "/api/catalog");
  resolve(Response.json({ lessons: [lesson] }));
  await setImmediate();
  assert.equal(document.querySelector("h1").textContent, "Lesson library");
  assert.equal(document.querySelector("h2").textContent, lesson.title);
  assert.equal(
    document.querySelector(".library-author").textContent,
    "By " + lesson.author,
  );
  assert.equal(
    document.querySelector(".library-duration").textContent,
    "1 hr 50 min",
  );
  assert.equal(
    document.querySelector(".library-ribbon path").getAttribute("fill"),
    lesson.accent,
  );
  assert.deepEqual(findHtmlProblems(document), []);
  const photo = document.querySelector("article img");
  assert.equal(photo.src, address + "/api/covers/" + lesson.sha256);
  photo.dispatchEvent(new app.window.Event("error"));
  assert.ok(document.querySelector(".library-art .library-mark"));
  assert.ok(!document.querySelector(".library-start").disabled);
});

it("opens saved lessons while the catalog is offline", async () => {
  const { document, calls } = await home(async (url) =>
    url === "/api/catalog"
      ? Response.json({ lessons: [lesson], offline: true })
      : new Response(null, { status: 204 }),
  );
  assert.equal(
    document.querySelector('[role="status"]').textContent,
    "Offline · 1 saved lesson",
  );
  const visited = [];
  globalThis.location = { assign: (url) => visited.push(url) };
  document.querySelector(".library-start").click();
  await setImmediate();
  assert.equal(
    calls.mock.calls[1].arguments[0],
    "/api/lessons/" + lesson.sha256,
  );
  assert.deepEqual(visited, ["/play/" + lesson.sha256 + "/"]);
});

it("refreshes a saved library and clears the offline notice once synced", async () => {
  const { promise, resolve } = Promise.withResolvers();
  const replies = [
    Response.json({ lessons: [lesson], offline: true }),
    promise,
  ];
  const { document } = await home(() => Promise.resolve(replies.shift()));
  const status = document.querySelector('[role="status"]');
  const refresh = document.querySelector(".library-refresh");
  refresh.click();
  assert.equal(status.textContent, "Syncing lessons…");
  assert.ok(refresh.disabled);
  resolve(Response.json({ lessons: [lesson], offline: false }));
  await setImmediate();
  assert.equal(status.textContent, "1 lesson");
  assert.ok(!refresh.disabled);
  assert.ok(!document.querySelector(".library-start").disabled);
});

it("lets the student retry an unavailable catalog, empty result or invalid response", async () => {
  const replies = [
    new Response(null, { status: 503 }),
    Response.json({ lessons: [] }),
    Response.json({ lessons: [{ ...lesson, sha256: "../outside" }] }),
    Response.json({ lessons: [{ ...lesson, accent: "url(example)" }] }),
    Response.json({ lessons: [lesson], offline: "false" }),
    Response.json({ lessons: [lesson] }),
  ];
  const { document } = await home(() => Promise.resolve(replies.shift()));
  const refresh = document.querySelector(".library-refresh");
  for (const expected of [
    "Couldn’t load the library",
    "No lessons yet",
    "Couldn’t load the library",
    "Couldn’t load the library",
    "Couldn’t load the library",
  ]) {
    assert.equal(document.querySelector("h2").textContent, expected);
    assert.equal(document.querySelector(".library-start"), null);
    refresh.click();
    await setImmediate();
  }
  assert.equal(document.querySelector("h2").textContent, lesson.title);
});

it("opens only the selected lesson, retries failed opens and restores the library on Back", async () => {
  const second = {
    ...lesson,
    id: "two",
    sha256: "b".repeat(64),
    style: "mono",
    title: "<em>News</em>",
  };
  const catalog = () => Response.json({ lessons: [lesson, second] });
  const { promise, resolve } = Promise.withResolvers();
  const replies = [
    catalog(),
    promise,
    new Response(null, { status: 204 }),
    catalog(),
  ];
  const { document, calls } = await home(() =>
    Promise.resolve(replies.shift()),
  );
  const buttons = document.querySelectorAll(".library-start");
  assert.equal(buttons.length, 2);
  assert.equal(
    document.querySelector(".library-title[data-style='mono']").textContent,
    second.title,
  );
  assert.equal(document.querySelector("article em"), null);
  const visited = [];
  globalThis.location = { assign: (url) => visited.push(url) };
  buttons[1].click();
  buttons[0].click();
  buttons[1].click();
  assert.ok([...buttons].every((b) => b.disabled));
  assert.equal(calls.mock.callCount(), 2);
  const [path, options] = calls.mock.calls[1].arguments;
  assert.equal(path, "/api/lessons/" + second.sha256);
  assert.equal(options.method, "POST");
  assert.equal(options.headers["Content-Type"], "application/json");
  resolve(new Response(null, { status: 502 }));
  await setImmediate();
  assert.deepEqual(visited, []);
  assert.equal(buttons[1].textContent, "Try again");
  assert.ok(
    document.querySelector("article:last-child [role=alert]").textContent,
  );
  buttons[1].click();
  await setImmediate();
  assert.deepEqual(visited, ["/play/" + second.sha256 + "/"]);
  assert.equal(calls.mock.calls[2].arguments[0], path);
  app.window.dispatchEvent(
    new app.window.PageTransitionEvent("pageshow", { persisted: true }),
  );
  await setImmediate();
  assert.equal(calls.mock.callCount(), 4);
  assert.ok(!document.querySelector(".library-start").disabled);
});

it("keeps the catalog reachable outside player actions and scopes the lesson, tutor and notebook together", async () => {
  const path = "/play/" + lesson.sha256 + "/";
  app = await boot({ lesson: true, address: address + path });
  const frame = app.document.querySelector("iframe");
  assert.equal(frame.src, address + path + "lesson");
  assert.equal(app.socket.url, "ws://127.0.0.1:7910" + path + "ws");
  app.window.teachpad.setLessonActions([{ label: "Help", run: () => {} }]);
  assert.equal(
    app.document.querySelector(".page-end a").href,
    address + "/home",
  );
  const storage = app.window.sessionStorage;
  const other = "teachpad:checkpoint:/play/" + "b".repeat(64) + "/";
  const key = "teachpad:checkpoint:" + path;
  storage.setItem(other, "another lesson");
  storage.setItem("teachpad:checkpoint", "local file");
  storage.setItem(key, "this lesson");
  let port;
  frame.contentWindow.postMessage = (start, origin, ports) => {
    assert.equal(start.checkpoint, "this lesson");
    [port] = ports;
  };
  frame.dispatchEvent(new app.window.Event("load"));
  try {
    const next = app.document.querySelector(".page-end .continue");
    const updated = new Promise((done) => {
      const observer = new app.window.MutationObserver(() => {
        observer.disconnect();
        done();
      });
      observer.observe(next, { attributeFilter: ["disabled"] });
    });
    port.postMessage({
      previous: false,
      next: true,
      place: "Part one",
      checkpoint: "advanced",
    });
    await updated;
    assert.equal(storage.getItem(key), "advanced");
    assert.equal(storage.getItem(other), "another lesson");
    assert.equal(storage.getItem("teachpad:checkpoint"), "local file");
  } finally {
    port.close();
  }
});
