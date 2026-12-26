// The composer at the foot of the chat: an edit box, a record button and a
// send button. It has four looks: empty, with text, recording, and
// disabled while the tutor replies.
import "./composer.css";
import { button, el, icon } from "../dom";
import { wording } from "../wording";
import { dictate, MicrophoneError } from "./dictation";
import { Draft } from "./draft";
import type { ChatStatus } from "./status";

export class Composer {
  readonly form: HTMLFormElement;
  readonly mic: HTMLButtonElement;
  readonly #draft = new Draft();
  readonly #field = this.#draft.field;
  readonly #send: HTMLButtonElement;
  readonly #onSend: (text: string) => void;
  readonly #status: ChatStatus;
  #isDisabled = false;
  #take: AbortController | null = null;
  #stop: ((action: "review" | "send") => void) | null = null;

  constructor(status: ChatStatus, onSend: (text: string) => void) {
    this.#status = status;
    window.addEventListener("pagehide", () => this.#cancel());
    this.#onSend = onSend;
    this.form = el("form", "composer");
    this.form.setAttribute("autocomplete", "off");

    const label = el("label", "visually-hidden", wording.chat.composer);
    label.htmlFor = this.#field.id;
    this.#field.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
        event.preventDefault();
        if (!event.repeat) this.submit();
      }
    });

    this.mic = button("mic");
    this.mic.append(icon("mic"));
    this.#send = el("button", "send");
    this.#send.type = "submit";
    this.#send.append(icon("send"));
    this.form.append(
      label,
      this.#field,
      this.#draft.preview,
      this.mic,
      this.#send,
    );
    this.#draw();
  }

  /** The student typed into the edit box. */
  type(): void {
    if (!this.#take) this.#status.dictation(null);
    this.#draw();
  }

  /** The student pressed Send, or Enter in the edit box. */
  submit(): void {
    if (this.#isDisabled) return;
    if (this.#take) {
      this.#stop?.("send");
      return;
    }
    this.#sendDraft();
  }

  #sendDraft(): void {
    const text = this.#field.value.trim();
    if (text === "") return;
    this.#field.value = "";
    this.#draw();
    this.#onSend(text);
  }

  /** A second press finishes a recording or cancels a pending request. */
  toggleRecording(): void {
    if (this.#isDisabled) return;
    if (this.#stop) {
      this.#stop("review");
    } else if (this.#take) {
      this.#cancel();
    } else {
      this.#take = new AbortController();
      void this.#dictate(this.#take.signal);
    }
  }

  async #dictate(signal: AbortSignal): Promise<void> {
    let sendWhenReady = false;
    this.#status.dictation("preparing");
    this.#draw();
    try {
      const text = await dictate(signal, {
        requesting: () => this.#status.dictation("requesting"),
        started: (stop) => {
          this.#draft.begin();
          this.#stop = (action) => {
            sendWhenReady = action === "send";
            stop();
          };
          this.#status.dictation("recording");
          this.#draw();
        },
        level: (value) => this.#status.level(value),
        preview: (stable, tentative) => this.#draft.show(stable, tentative),
        stopped: () => {
          this.#stop = null;
          this.#status.dictation("transcribing");
          this.#draw();
        },
      });
      if (signal.aborted) return;
      this.#draft.finish(text);
      this.#status.dictation(text ? null : "noSpeech");
      if (!text) return;
    } catch (error) {
      if (!signal.aborted) {
        this.#draft.finish();
        this.#status.dictation(
          error instanceof MicrophoneError ? "micError" : "speechError",
        );
      }
      return;
    } finally {
      if (!signal.aborted) {
        this.#take = null;
        this.#stop = null;
        this.#draw();
        this.#field.focus();
      }
    }
    if (sendWhenReady) this.#sendDraft();
  }

  #cancel(): void {
    this.#take?.abort();
    this.#take = null;
    this.#stop = null;
    this.#draft.finish();
    this.#status.dictation(null);
    this.#draw();
  }

  /** Locks the composer while the tutor replies. */
  setDisabled(isDisabled: boolean): void {
    this.#isDisabled = isDisabled;
    if (isDisabled) this.#cancel();
    else this.#draw();
  }

  #draw(): void {
    const isRecording = this.#stop !== null;
    this.form.classList.toggle("recording", isRecording);
    this.form.classList.toggle("disabled", this.#isDisabled);
    this.#field.disabled = this.#isDisabled;
    this.mic.disabled = this.#isDisabled;
    this.#send.disabled =
      this.#isDisabled ||
      (this.#take ? !isRecording : this.#field.value.trim() === "");
    const send = isRecording ? wording.chat.sendRecording : wording.chat.send;
    this.#send.setAttribute("aria-label", send);
    this.#send.title = send;

    const name = isRecording
      ? wording.chat.stopRecording
      : this.#take
        ? wording.chat.cancelDictation
        : wording.chat.record;
    this.mic.setAttribute("aria-label", name);
    this.mic.title = name;
    this.mic.replaceChildren(icon(this.#take ? "stop" : "mic"));
  }
}
