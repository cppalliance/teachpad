import assert from "node:assert/strict";
import { afterEach, it, mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { boot } from "./helpers/boot.mjs";
import { chatFrame } from "./helpers/frames.mjs";
import { connectPack } from "./helpers/pack.mjs";
import { findHtmlProblems } from "./helpers/html-rules.mjs";

const page = {
  id: "walk-1.snow",
  number: 2,
  title: "Snow",
  system: "Encourage curiosity.",
  user: "Notice the ears.",
};
const next = {
  id: "walk-2.beach",
  number: 3,
  title: "Beach",
  system: "",
  user: "Sand",
};
const path = "/play/" + "a".repeat(64) + "/";
const address = "http://127.0.0.1:7910" + path;
const receipt = { count: 1, path: "reviews/example.md" };
let app;

afterEach(() => {
  app?.close();
  mock.timers.reset();
  mock.restoreAll();
});

function submit(text) {
  const field = app.document.querySelector("#draft");
  field.value = text;
  field.dispatchEvent(new app.window.Event("input", { bubbles: true }));
  app.document.querySelector(".send").click();
  return field;
}

async function review(t, ...responses) {
  const fetch = mock.method(globalThis, "fetch", async () => responses.shift());
  app = await boot({ lesson: true, review: true, address });
  await setImmediate();
  const store = app.window.sessionStorage;
  store.setItem("teachpad:checkpoint:" + path, "student");
  const update = connectPack(app, t, { review: true });
  await update(page);
  assert.equal(store.getItem("teachpad:checkpoint:" + path), "student");
  assert.equal(store.getItem("teachpad:review:checkpoint:" + path), page.title);
  const find = (selector) => app.document.querySelector(selector);
  return { update, find, calls: () => fetch.mock.calls, store };
}

it("labels Home only when review was enabled by the host", async () => {
  mock.method(globalThis, "fetch", async () => Response.json({ lessons: [] }));
  app = await boot({ home: true, review: true });
  assert.equal(
    app.document.querySelector(".library-review").textContent,
    "Review mode",
  );
  assert.deepEqual(app.sockets, []);
});

it("uses the current page in normal turns, suggestions and regeneration without starting review", async (t) => {
  const fetch = mock.method(globalThis, "fetch");
  app = await boot({ lesson: true, address });
  assert.equal(app.document.querySelector(".review"), null);
  const update = connectPack(app, t);
  await update(page);
  submit("Why?");
  app.deliver(
    chatFrame({
      entries: [{ kind: "assistant", text: "Hello", at: 1 }],
      suggestions: ["Look closer"],
    }),
  );
  await update(next);
  app.document.querySelector(".chip").click();
  app.document.querySelector('[data-act="regen"]').click();
  assert.deepEqual(app.sent(), [
    { type: "say", text: "Why?", page },
    { type: "say", text: "Look closer", page: next },
    { type: "regenerate", page: next },
  ]);
  for (const change of [
    { id: "../unsafe" },
    { id: "a".repeat(121) },
    { number: 0 },
    { number: 100001 },
    { number: 1.5 },
    { title: " " },
    { title: "x".repeat(161) },
    { system: "x".repeat(2001) },
    { user: "x".repeat(4001) },
  ]) {
    await update({ ...page, ...change }, "Another section");
    submit("Continue");
    assert.deepEqual(app.sent().at(-1), { type: "say", text: "Continue" });
  }
  assert.equal(fetch.mock.callCount(), 0);
});

it("preserves the page and id through a failed write and retry without repeating the tutor turn", async (t) => {
  const request = Promise.withResolvers();
  const { update, find, calls, store } = await review(
    t,
    Response.json({ ...receipt, count: 0 }),
    request.promise,
    Response.json(receipt),
  );
  app.deliver(chatFrame({ state: "unavailable", suggestions: ["Help"] }));
  assert.ok(find(".chips").hidden);
  assert.equal(find(".review-mode").textContent, "Review mode");
  assert.deepEqual(findHtmlProblems(app.document), []);
  const field = submit("Explain the first photograph");
  const pending = "teachpad:review:pending:" + path;
  const saved = JSON.parse(store.getItem(pending));
  assert.match(saved.id, /^[a-zA-Z0-9-]{1,64}$/);
  assert.deepEqual(saved.page, page);
  assert.equal(field.value, saved.text);
  assert.ok(field.readOnly && find(".send").disabled);
  await update(next);
  request.resolve(new Response(null, { status: 503 }));
  await setImmediate();
  assert.equal(field.value, saved.text);
  assert.match(find(".review-status").textContent, /unconfirmed/);
  find(".review-retry").click();
  await setImmediate();
  assert.equal(field.value, "");
  assert.equal(field.readOnly, false);
  assert.equal(store.getItem(pending), null);
  assert.equal(find(".review-status").textContent, "1 note saved");
  assert.equal(calls().length, 3);
  assert.equal(calls()[0].arguments[0], path + "review/notes");
  for (const call of calls().slice(1)) {
    const [url, opts] = call.arguments;
    assert.equal(url, path + "review/notes");
    assert.equal(opts.method, "POST");
    assert.equal(opts.headers["Content-Type"], "application/json");
    assert.equal(opts.keepalive, true);
    assert.deepEqual(JSON.parse(opts.body), saved);
  }
  assert.deepEqual(app.sent(), [{ type: "say", text: saved.text, page }]);
});

it("keeps a legacy pack's place while offline and retries unconfirmed notes on leaving", async (t) => {
  const { update, find, calls } = await review(
    t,
    Response.json(receipt),
    Response.json({}),
    Response.json(receipt),
  );
  mock.timers.enable({ apis: ["setTimeout"] });
  app.socket.drop();
  await update(undefined, "The dunes");
  const field = submit("Add an example");
  await setImmediate();
  assert.equal(field.value, "Add an example");
  app.window.dispatchEvent(new app.window.PageTransitionEvent("pagehide"));
  await setImmediate();
  assert.equal(find(".review-status").textContent, "1 note saved");
  const first = JSON.parse(calls()[1].arguments[1].body);
  assert.equal(first.page.title, "The dunes");
  assert.deepEqual(JSON.parse(calls()[2].arguments[1].body), first);
  assert.deepEqual(app.sent(), []);
});

it("retries a saved in-flight note after reload without claiming another pack's note", async (t) => {
  const pending = "teachpad:review:pending:" + path;
  const other = "teachpad:review:pending:/";
  const note = { page, text: "Keep this note", id: "recovered-3" };
  const request = Promise.withResolvers();
  const fetch = mock.method(globalThis, "fetch", () => request.promise);
  app = await boot({
    lesson: true,
    review: true,
    address,
    session: {
      [pending]: JSON.stringify(note),
      [other]: JSON.stringify({ ...note, id: "other-1" }),
      ["teachpad:review:checkpoint:" + path]: "revisit",
    },
  });
  connectPack(app, t, { review: true, checkpoint: "revisit" });
  const field = app.document.querySelector("#draft");
  assert.equal(field.value, note.text);
  assert.equal(fetch.mock.callCount(), 1);
  assert.deepEqual(JSON.parse(fetch.mock.calls[0].arguments[1].body), note);
  request.resolve(Response.json(receipt));
  await setImmediate();
  assert.equal(field.value, "");
  assert.equal(app.window.sessionStorage.getItem(pending), null);
  assert.ok(app.window.sessionStorage.getItem(other));
  assert.deepEqual(app.sent(), []);
});

it("leaves an oversized UTF-8 note editable", async (t) => {
  const { find, calls } = await review(t, Response.json(receipt));
  const text = "🍍".repeat(8193);
  const field = submit(text);
  assert.equal(field.value, text);
  assert.equal(field.readOnly, false);
  assert.match(find(".review-status").textContent, /too long/);
  assert.equal(calls().length, 1);
  assert.deepEqual(app.sent(), []);
});

for (const formatted of [false, true]) {
  it(`offers the ${formatted ? "organized" : "original"} saved Markdown without an automatic download`, async (t) => {
    const { find, calls } = await review(
      t,
      Response.json(receipt),
      new Response(null, { status: 500 }),
      Response.json({ ...receipt, formatted, markdown: "# Field notes" }),
    );
    const save = find(".review-save");
    save.click();
    await setImmediate();
    assert.match(
      find(".review-status").textContent,
      /original notes are saved/,
    );
    save.click();
    await setImmediate();
    const [url, options] = calls()[2].arguments;
    assert.equal(url, path + "review/save");
    assert.equal(options.method, "POST");
    assert.deepEqual(JSON.parse(options.body), {});
    assert.match(
      find(".review-details").textContent,
      formatted ? /Review saved/ : /without AI formatting/,
    );
    assert.ok(find(".review-path").textContent.includes(receipt.path));
    const link = find(".review-download");
    assert.match(link.href, /^blob:/);
    assert.equal(link.download, "teachpad-review.md");
    URL.revokeObjectURL(link.href);
  });
}
