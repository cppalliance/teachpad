import { button, el } from "./dom";
import { wording } from "./wording";

interface LessonAction {
  label: string;
  run: () => void;
  disabled?: boolean;
}

export type Direction = "previous" | "next";

declare global {
  interface Window {
    teachpad: {
      setLessonActions(actions: readonly LessonAction[]): void;
    };
  }
}

/** The app owns navigation. A lesson can supply two extra actions on the left. */
export class LessonBar {
  readonly element = el("nav", "textbook page-end");
  readonly #previous = button("btn neutral", wording.page.previous);
  readonly #next = button("btn continue", wording.page.next);
  readonly #actions = el("div", "lesson-actions");

  constructor(navigate: (direction: Direction) => void) {
    this.element.setAttribute("aria-label", wording.page.pages);
    const home = el("a", "btn home-link", wording.page.home);
    home.href = "/home";
    this.element.append(home, this.#actions, this.#previous, this.#next);
    this.update(false, false);
    const signal = (direction: Direction): void => {
      const event = new window.CustomEvent("teachpad:navigate", {
        detail: { direction },
        cancelable: true,
      });
      if (window.dispatchEvent(event)) navigate(direction);
    };
    this.#previous.addEventListener("click", () => signal("previous"));
    this.#next.addEventListener("click", () => signal("next"));
    window.teachpad = {
      setLessonActions: (actions) => this.#setActions(actions),
    };
  }

  update(canGoBack: boolean, canGoForward: boolean): void {
    this.#previous.disabled = !canGoBack;
    this.#next.disabled = !canGoForward;
  }

  clear(): void {
    this.#actions.replaceChildren();
  }

  #setActions(actions: readonly LessonAction[]): void {
    if (!Array.isArray(actions) || actions.length > 2) {
      throw new RangeError("Expected up to two lesson actions");
    }
    const buttons = actions.map(({ label, run, disabled }: LessonAction) => {
      if (
        typeof label !== "string" ||
        !label.trim() ||
        typeof run !== "function" ||
        (disabled !== undefined && typeof disabled !== "boolean")
      ) {
        throw new TypeError("A lesson action needs a label and a run function");
      }
      const control = button("btn neutral", label.trim());
      control.title = label.trim();
      control.disabled = disabled ?? false;
      control.addEventListener("click", () => run());
      return control;
    });
    this.#actions.replaceChildren(...buttons);
  }
}
