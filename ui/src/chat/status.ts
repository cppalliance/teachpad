import { el } from "../dom";
import type { ChatFrame } from "../protocol";
import { wording } from "../wording";

type Connection = ChatFrame["state"] | "connecting" | "offline";
export type Dictation =
  | "recording"
  | "requesting"
  | "transcribing"
  | "transcribingToSend"
  | "micError"
  | "noSpeech"
  | "speechError";

/** Speech is private to this window. The tutor's activity is shared. */
export class ChatStatus {
  readonly element = el("footer", "tutor tutor-status");
  readonly #text = el("span");
  #connection: Connection = "connecting";
  #dictation: Dictation | null = null;

  constructor() {
    const led = el("span", "activity-led");
    led.setAttribute("aria-hidden", "true");
    this.element.setAttribute("role", "status");
    this.element.append(led, this.#text);
    this.#draw();
  }

  connection(state: Connection): void {
    this.#connection = state;
    this.#draw();
  }

  dictation(state: Dictation | null): void {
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
