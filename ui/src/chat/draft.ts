import { el } from "../dom";
import { wording } from "../wording";

// Keep the draft and its selection untouched until the final result. Every
// hypothesis is a replacement at the same insertion point, never a delta.
export class Draft {
  readonly field = el("textarea", "field-area");
  readonly preview = el("div", "live-draft");
  #start = 0;
  #end = 0;

  constructor() {
    this.field.id = "draft";
    this.field.rows = 1;
    this.field.placeholder = wording.chat.composer;
    this.preview.hidden = true;
    this.preview.setAttribute("aria-live", "polite");
  }

  begin(): void {
    this.#start = this.field.selectionStart;
    this.#end = this.field.selectionEnd;
    this.field.readOnly = true;
  }

  show(stable: string, tentative: string): void {
    // Workshop holds back the last tentative word without splitting a word
    // at the stable boundary.
    const tail = /\s*\S+\s*$/u.exec(tentative);
    if (
      tail &&
      (tail.index > 0 || /^\s/u.test(tentative) || !/\S$/u.test(stable))
    ) {
      tentative = tentative.slice(0, tail.index);
    }
    const text = stable + tentative;
    this.field.hidden = text.length > 0;
    this.preview.hidden = !this.field.hidden;
    const mark = el("span", "tentative", tentative);
    this.preview.replaceChildren(
      this.field.value.slice(0, this.#start) + this.#space(text) + stable,
      mark,
      this.field.value.slice(this.#end),
    );
    if (this.field.hidden) mark.scrollIntoView({ block: "nearest" });
  }

  finish(text = ""): void {
    if (!this.field.readOnly) return;
    this.field.hidden = false;
    this.field.readOnly = false;
    this.preview.hidden = true;
    this.preview.replaceChildren();
    if (text) {
      this.field.setRangeText(
        this.#space(text) + text,
        this.#start,
        this.#end,
        "end",
      );
    } else {
      this.field.setSelectionRange(this.#start, this.#end);
    }
  }

  #space(text: string): string {
    return this.#start === this.field.value.length &&
      /\S$/u.test(this.field.value) &&
      /^\S/u.test(text)
      ? " "
      : "";
  }
}
