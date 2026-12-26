import assert from "node:assert/strict";

/** Drive the lesson over its private port. A rendered place confirms delivery. */
export function connectPack(app, t, expected) {
  const frame = app.document.querySelector("iframe");
  let port;
  let start;
  frame.contentWindow.postMessage = (message, origin, ports) => {
    start = message;
    [port] = ports;
  };
  frame.dispatchEvent(new app.window.Event("load"));
  t.after(() => port.close());
  assert.deepEqual(start, {
    type: "teachpad:start",
    checkpoint: "",
    pageContext: true,
    ...expected,
  });
  return (page, place = page.title) => {
    const current = app.document.querySelector(".who-place");
    const loaded = new Promise((resolve) => {
      const observer = new app.window.MutationObserver(() => {
        observer.disconnect();
        resolve();
      });
      observer.observe(current, { childList: true });
    });
    port.postMessage({
      previous: true,
      next: true,
      checkpoint: place,
      place,
      ...(page ? { page } : {}),
    });
    return loaded;
  };
}
