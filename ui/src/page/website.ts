import * as z from "zod";
import type { Direction, LessonBar } from "../lesson-bar";
import { pageContext, type PageContext, type PageFrame } from "../protocol";
import { wording } from "../wording";
import type { ShowPlace } from "./page-view";

const state = z.strictObject({
  previous: z.boolean(),
  next: z.boolean(),
  checkpoint: z.string().max(65536),
  place: z.string().max(160),
  page: pageContext.optional().catch(undefined),
});

/** Only the transferred port can update this tab's navigation and checkpoint. */
export class Website {
  readonly #frame = document.createElement("iframe");
  readonly #port: MessagePort;
  readonly #showPlace: ShowPlace;
  readonly #review: boolean;
  #place = "";
  #context?: PageContext;

  constructor(
    pane: HTMLElement,
    navigation: LessonBar,
    showPlace: ShowPlace,
    review: boolean,
  ) {
    this.#showPlace = showPlace;
    this.#review = review;
    const frame = this.#frame;
    frame.className = "lesson-site";
    frame.title = wording.page.untitled;
    frame.setAttribute("sandbox", "allow-scripts allow-downloads");
    frame.referrerPolicy = "no-referrer";
    const { port1, port2 } = new MessageChannel();
    // A local file has its own server. Catalog lessons share an origin.
    const path = location.pathname;
    const prefix = review
      ? "teachpad:review:checkpoint"
      : "teachpad:checkpoint";
    const key = path === "/" ? prefix : prefix + ":" + path;
    this.#port = port1;
    port1.addEventListener("message", (event: MessageEvent<unknown>) => {
      const update = state.safeParse(event.data);
      if (!update.success) return;
      const data = update.data;
      navigation.update(data.previous, data.next);
      this.#place = data.place;
      this.#context = data.page;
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
          {
            type: "teachpad:start",
            checkpoint,
            pageContext: true,
            ...(review ? { review: true } : {}),
          },
          "*",
          [port2],
        );
      },
      { once: true },
    );
    frame.src = new URL("./lesson", location.href).pathname;
    pane.append(frame);
  }

  /** Older packs may only describe the current place in the header. */
  context(): PageContext | undefined {
    if (this.#context || !this.#review) return this.#context;
    const title =
      this.#place.trim() ||
      this.#frame.title.trim().slice(0, 160) ||
      wording.page.untitled;
    return {
      id: "place-" + title.replace(/[^a-zA-Z0-9._-]+/g, "-").slice(0, 114),
      number: 1,
      title,
      system: "",
      user: "",
    };
  }

  show(frame: PageFrame): void {
    this.#frame.title = frame.page.section_title ?? wording.page.untitled;
    this.#showPlace(undefined, this.#place || this.#frame.title);
  }

  navigate(direction: Direction): void {
    this.#port.postMessage(direction, []);
  }
}
