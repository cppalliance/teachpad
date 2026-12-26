import { el, svg } from "../dom";
import type { ChatFrame } from "../protocol";
import { wording } from "../wording";

type Connection = ChatFrame["state"] | "connecting" | "offline";
export type Dictation =
  | "recording"
  | "preparing"
  | "requesting"
  | "transcribing"
  | "micError"
  | "noSpeech"
  | "speechError";

/** Speech is private to this window. The tutor's activity is shared. */
export class ChatStatus {
  readonly element = el("footer", "tutor tutor-status");
  readonly #text = el("span");
  readonly #wave = svg("path");
  readonly #levels = Array.from({ length: 24 }, () => 0);
  #connection: Connection = "connecting";
  #dictation: Dictation | null = null;

  constructor() {
    const led = el("span", "activity-led");
    led.setAttribute("aria-hidden", "true");
    this.element.setAttribute("role", "status");
    const wave = svg("svg", {
      class: "mic-wave",
      viewBox: "0 0 96 20",
      "aria-hidden": "true",
    });
    wave.append(this.#wave);
    this.element.append(this.#text, wave, led);
    this.#draw();
  }

  level(value: number): void {
    this.#levels.shift();
    this.#levels.push(value);
    this.#wave.setAttribute(
      "d",
      this.#levels
        .map((sample, i) => {
          const height = Math.round(sample * 8) + 0.5;
          return `M${i * 4 + 2} ${10 - height}v${2 * height}`;
        })
        .join(" "),
    );
  }

  connection(state: Connection): void {
    this.#connection = state;
    this.#draw();
  }

  dictation(state: Dictation | null): void {
    if (state === "recording") {
      this.#levels.fill(0);
      this.level(0);
    }
    this.#dictation = state;
    this.#draw();
  }

  #draw(): void {
    const state =
      this.#connection === "offline"
        ? "offline"
        : (this.#dictation ?? this.#connection);
    if (this.element.dataset["state"] === state) return;
    this.element.dataset["state"] = state;
    this.#text.textContent = wording.chat.status[state];
  }
}
