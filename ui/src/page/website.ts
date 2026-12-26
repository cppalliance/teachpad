import * as z from "zod";
import type { Direction, LessonBar } from "../lesson-bar";
import type { PageFrame } from "../protocol";
import { wording } from "../wording";
import type { ShowPlace } from "./page-view";

const state = z.strictObject({
  previous: z.boolean(),
  next: z.boolean(),
  checkpoint: z.string().max(65536),
  place: z.string().max(160),
});

/** Only the transferred port can update this tab's navigation and checkpoint. */
export class Website {
  readonly #frame = document.createElement("iframe");
  readonly #port: MessagePort;
  readonly #showPlace: ShowPlace;
  #place = "";

  constructor(pane: HTMLElement, navigation: LessonBar, showPlace: ShowPlace) {
    this.#showPlace = showPlace;
    const frame = this.#frame;
    frame.className = "lesson-site";
    frame.title = wording.page.untitled;
    frame.setAttribute("sandbox", "allow-scripts allow-downloads");
    frame.referrerPolicy = "no-referrer";
    const { port1, port2 } = new MessageChannel();
    // A local file has its own server. Catalog lessons share an origin.
    const path = location.pathname;
    const key =
      path === "/" ? "teachpad:checkpoint" : "teachpad:checkpoint:" + path;
    this.#port = port1;
    port1.addEventListener("message", (event: MessageEvent<unknown>) => {
      const update = state.safeParse(event.data);
      if (!update.success) return;
      const data = update.data;
      navigation.update(data.previous, data.next);
      this.#place = data.place;
      showPlace(undefined, data.place || frame.title);
      try {
        window.sessionStorage.setItem(key, data.checkpoint);
      } catch {
        /* Storage can be disabled by the webview. */
      }
    });
    port1.start();
    frame.addEventListener(
      "load",
      () => {
        let checkpoint = "";
        try {
          checkpoint = window.sessionStorage.getItem(key) ?? "";
        } catch {
          /* Start fresh. */
        }
        // A sandboxed document has an opaque origin. Transfer to this frame only.
        frame.contentWindow?.postMessage(
          { type: "teachpad:start", checkpoint },
          "*",
          [port2],
        );
      },
      { once: true },
    );
    frame.src = new URL("./lesson", location.href).pathname;
    pane.replaceChildren(frame);
  }

  show(frame: PageFrame): void {
    this.#frame.title = frame.page.section_title ?? wording.page.untitled;
    this.#showPlace(undefined, this.#place || this.#frame.title);
  }

  navigate(direction: Direction): void {
    this.#port.postMessage(direction, []);
  }
}
