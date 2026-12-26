import * as z from "zod";
import { button, el, icon, svg } from "../dom";
import { wording } from "../wording";
import "./library.css";

const text = wording.library;
const lesson = z.object({
  id: z.string().min(1),
  title: z.string().trim().min(1),
  author: z.string().trim().min(1),
  summary: z.string(),
  estimatedMinutes: z.int().positive(),
  level: z.string(),
  style: z.enum(["serif", "sans", "mono"]),
  accent: z.string().regex(/^#[0-9a-fA-F]{6}$/),
  cover: z.string(),
  archive: z.string(),
  sha256: z.string().regex(/^[0-9a-f]{64}$/),
  bytes: z.int().positive(),
});
const catalog = z.object({
  lessons: z.array(lesson),
  offline: z.boolean().optional(),
});
type Lesson = z.infer<typeof lesson>;

function mark(): SVGElement {
  const book = svg("svg", {
    viewBox: "0 0 40 40",
    "aria-hidden": "true",
    class: "library-mark",
  });
  book.append(
    svg("path", {
      d: "M2 10Q12 10 18 16V34Q10 29 2 29ZM38 10Q28 10 22 16V34Q30 29 38 29Z",
    }),
    svg("path", { d: "M20 0Q21 6 27 7Q21 8 20 14Q19 8 13 7Q19 6 20 0Z" }),
  );
  return book;
}

function cover(item: Lesson): HTMLElement {
  const art = el("div", "library-art");
  const photo = el("img");
  photo.width = 800;
  photo.height = 400;
  photo.alt = "";
  photo.loading = "lazy";
  photo.addEventListener("error", () => photo.replaceWith(mark()), {
    once: true,
  });
  photo.src = "/api/covers/" + item.sha256;
  // Restrict author color to ornament. All text uses the host's contrast-tested palette.
  const ribbon = svg("svg", {
    class: "library-ribbon",
    "aria-hidden": "true",
    viewBox: "0 0 26 42",
  });
  ribbon.append(
    svg("path", { fill: item.accent, d: "M0 0H26V42L13 34L0 42Z" }),
  );
  art.append(photo, ribbon);
  return art;
}

function card(
  item: Lesson,
  index: number,
  open: (id: string) => Promise<void>,
): HTMLElement {
  const entry = el("article", "library-card");
  const copy = el("div", "library-copy");
  const meta = el("div", "library-meta");
  const duration = el(
    "span",
    "library-duration",
    text.duration(item.estimatedMinutes),
  );
  duration.prepend(icon("clock"));
  meta.append(el("span", "library-level", item.level), duration);
  const title = el("h2", "library-title", item.title);
  title.dataset.style = item.style;
  title.id = "lesson-" + index;
  const start = button("library-start", text.start);
  start.id = "open-" + index;
  start.setAttribute("aria-labelledby", start.id + " " + title.id);
  const problem = el("p", "library-error");
  problem.setAttribute("role", "alert");
  start.addEventListener("click", () => {
    problem.textContent = "";
    start.textContent = text.opening;
    void open(item.sha256).catch(() => {
      start.textContent = text.retry;
      problem.textContent = text.openFailed;
      start.focus();
    });
  });
  copy.append(
    meta,
    title,
    el("p", "library-author", text.by(item.author)),
    el("p", "library-summary", item.summary),
    start,
    problem,
  );
  entry.append(cover(item), copy);
  return entry;
}

/** Display the server's catalog instead of starting a lesson session. */
export function showLibrary(main: HTMLElement, review: boolean): void {
  document.body.className = "library";
  main.className = "library-main";
  const header = el("header", "library-header");
  const brand = el("div", "library-brand", text.brand);
  brand.prepend(mark());
  if (review) brand.append(el("span", "library-review", wording.review.mode));
  const refresh = button("library-refresh", text.refresh);
  header.append(brand, refresh);
  main.before(header);
  const heading = el("div", "library-heading");
  const status = el("span", "library-status");
  status.setAttribute("role", "status");
  heading.append(el("h1", "", text.title), status);
  const shelf = el("div", "library-shelf");
  main.replaceChildren(heading, shelf);

  function busy(value: boolean): void {
    refresh.disabled = value;
    for (const control of shelf.querySelectorAll("button"))
      control.disabled = value;
  }

  async function open(id: string): Promise<void> {
    busy(true);
    try {
      const response = await fetch("/api/lessons/" + id, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: "{}",
      });
      if (response.status !== 204)
        throw new Error("Could not prepare the lesson");
      location.assign("/play/" + id + "/");
    } catch (error) {
      busy(false);
      throw error;
    }
  }

  function message(title: string, hint: string): void {
    const notice = el("section", "library-notice");
    notice.append(mark(), el("h2", "", title), el("p", "", hint));
    shelf.replaceChildren(notice);
  }

  function load(): void {
    refresh.disabled = true;
    refresh.textContent = text.refresh;
    status.classList.remove("visually-hidden");
    status.textContent = text.loading;
    shelf.replaceChildren();
    void fetch("/api/catalog", { cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) throw new Error("Could not load the lesson catalog");
        const data: unknown = await response.json();
        const { lessons, offline } = catalog.parse(data);
        status.textContent = text.count(lessons.length, offline);
        if (lessons.length === 0) message(text.empty, text.emptyHint);
        else
          shelf.replaceChildren(
            ...lessons.map((entry, i) => card(entry, i, open)),
          );
        refresh.disabled = false;
      })
      .catch(() => {
        status.classList.add("visually-hidden");
        status.textContent = text.unavailable;
        message(text.unavailable, text.offlineHint);
        refresh.textContent = text.retry;
        refresh.disabled = false;
      });
  }

  // Back can restore this entire document, including a pending button.
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) load();
  });
  refresh.addEventListener("click", load);
  load();
}
