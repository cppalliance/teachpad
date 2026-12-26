import * as z from "zod";
import { button, el } from "../dom";
import { pageContext, type PageContext } from "../protocol";
import { wording } from "../wording";
import "./review.css";

const copy = wording.review;
const receipt = z.object({
  count: z.int().nonnegative(),
  path: z.string().min(1),
});
const report = receipt.extend({ formatted: z.boolean(), markdown: z.string() });
const encoder = new TextEncoder();
const note = z.strictObject({
  id: z.string().regex(/^[a-zA-Z0-9-]{1,64}$/),
  page: pageContext,
  text: z
    .string()
    .min(1)
    .refine((s) => encoder.encode(s).length <= 32768),
});
type Note = z.infer<typeof note>;
type Operation = "load" | "post" | "save";

async function request(operation: Operation, pending?: Note): Promise<unknown> {
  const url = operation === "save" ? "./review/save" : "./review/notes";
  const body = JSON.stringify(pending ?? {});
  const response = await fetch(
    new URL(url, location.href).pathname,
    operation === "load"
      ? { cache: "no-store", signal: AbortSignal.timeout(15000) }
      : {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body,
          signal: AbortSignal.timeout(operation === "save" ? 180000 : 15000),
          // A typical note can finish on the way Home. Large escaped bodies
          // exceed the browser's keepalive quota and rely on the stored retry.
          keepalive:
            operation === "post" && encoder.encode(body).length <= 65536,
        },
  );
  if (!response.ok) throw new Error("Review request failed");
  return response.json();
}

/** The tutor socket can fail independently of the local review notebook. */
export class Review {
  readonly element = el("div", "review");
  readonly #status = el("span", "review-status");
  readonly #save = button("review-save", copy.save);
  readonly #retry = button("review-retry", copy.retry);
  readonly #details = el("div", "review-details");
  readonly #key = "teachpad:review:pending:" + location.pathname;
  readonly #pendingNote: (text: string | null) => void;
  #pending?: Note;
  #version = 0;
  #url?: string;

  constructor(pendingNote: (text: string | null) => void) {
    this.#pendingNote = pendingNote;
    this.#status.setAttribute("role", "status");
    this.element.append(
      el("strong", "review-mode", copy.mode),
      this.#status,
      this.#retry,
      this.#save,
      this.#details,
    );
    this.#save.addEventListener("click", () => this.#run("save"));
    this.#retry.addEventListener("click", () =>
      this.#run(this.#pending ? "post" : "load"),
    );
    try {
      const raw = window.sessionStorage.getItem(this.#key);
      if (raw) this.#pending = note.parse(JSON.parse(raw));
    } catch {
      // The webview can deny storage. In-memory retries still use the original ID.
    }
    if (this.#pending) pendingNote(this.#pending.text);
    this.#run(this.#pending ? "post" : "load");
    window.addEventListener("pagehide", () => {
      if (this.#pending && !this.#retry.hidden) this.#run("post");
    });
  }

  /** A failed write is retried here, never by replaying the tutor message. */
  record(page: PageContext, text: string): boolean {
    const result = note.safeParse({ id: crypto.randomUUID(), page, text });
    if (!result.success) {
      this.#status.textContent = copy.tooLong;
      return false;
    }
    this.#pending = result.data;
    this.#pendingNote(text);
    this.#remember();
    this.#run("post");
    return true;
  }

  #remember(): void {
    try {
      if (this.#pending)
        window.sessionStorage.setItem(this.#key, JSON.stringify(this.#pending));
      else window.sessionStorage.removeItem(this.#key);
    } catch {
      // Keep the text in the composer until an acknowledgement.
    }
  }

  #run(operation: Operation): void {
    // A late initial GET or export must never overwrite a newer note's receipt.
    const version = ++this.#version;
    this.#save.disabled = true;
    this.#retry.hidden = true;
    this.#status.textContent = {
      load: copy.loading,
      post: copy.saving,
      save: copy.organizing,
    }[operation];
    if (this.#url) URL.revokeObjectURL(this.#url);
    this.#url = undefined;
    this.#details.replaceChildren();
    void request(operation, this.#pending)
      .then((data) => {
        if (version !== this.#version) return;
        const { count, path } = receipt.parse(data);
        if (operation === "save") this.#download(report.parse(data));
        if (operation === "post") {
          if (count === 0) throw new Error("Review note was not acknowledged");
          this.#pending = undefined;
          this.#remember();
          this.#pendingNote(null);
        }
        this.#status.textContent = copy.count(count);
        this.#status.title = path;
        this.#save.disabled = count === 0;
      })
      .catch(() => {
        if (version !== this.#version) return;
        this.#status.textContent = {
          load: copy.loadError,
          post: copy.postError,
          save: copy.exportError,
        }[operation];
        this.#save.disabled = operation !== "save";
        this.#retry.hidden = operation === "save";
      });
  }

  #download(data: z.infer<typeof report>): void {
    const link = el("a", "review-download", copy.download);
    this.#url = URL.createObjectURL(
      new Blob([data.markdown], { type: "text/markdown;charset=utf-8" }),
    );
    link.href = this.#url;
    link.download = "teachpad-review.md";
    const heading = el(
      "strong",
      "",
      data.formatted ? copy.formatted : copy.raw,
    );
    this.#details.append(
      heading,
      link,
      el("span", "review-path", copy.path + " " + data.path),
    );
  }
}
