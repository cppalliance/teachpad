// The composer at the foot of the chat: an edit box, a record button and a
// send button. It has four looks: empty, with text, recording, and
// disabled while the tutor replies.
import "./composer.css";
import { button, el, icon } from "../dom";
import { wording } from "../wording";
import { capture, transcribe } from "./dictation";
import type { ChatStatus } from "./status";

// Two minutes of PCM16 fit within the local speech endpoint's 4 MiB limit.
const LIMIT_SECONDS = 120;
const SECOND_MS = 1000;

function clockText(seconds: number): string {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

export class Composer {
  readonly form: HTMLFormElement;
  readonly mic: HTMLButtonElement;
  readonly #field: HTMLInputElement;
  readonly #send: HTMLButtonElement;
  readonly #recordTime: HTMLElement;
  readonly #onSend: (text: string) => void;
  readonly #status: ChatStatus;
  #isDisabled = false;
  #take: AbortController | null = null;
  #stop: ((action: "review" | "send") => void) | null = null;
  #recording: ReturnType<typeof setInterval> | null = null;

  constructor(status: ChatStatus, onSend: (text: string) => void) {
    this.#status = status;
    window.addEventListener("pagehide", () => this.#cancel());
    this.#onSend = onSend;
    this.form = el("form", "composer");
    this.form.setAttribute("autocomplete", "off");

    const label = el("label", "visually-hidden", wording.chat.composer);
    this.#field = el("input", "field-area");
    this.#field.id = "draft";
    this.#field.type = "text";
    this.#field.placeholder = wording.chat.composer;
    label.htmlFor = this.#field.id;

    // The recording look: a red dot, the time and a row of level bars.
    const recording = el("div", "rec-area");
    this.#recordTime = el("span", "rec-time", clockText(0));
    const bars = el("span", "rec-bars");
    bars.setAttribute("aria-hidden", "true");
    recording.append(el("span", "rec-dot"), this.#recordTime, bars);

    this.mic = button("mic");
    this.mic.append(icon("mic"));
    this.#send = el("button", "send");
    this.#send.type = "submit";
    this.#send.append(icon("send"));
    this.form.append(label, this.#field, recording, this.mic, this.#send);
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
    this.#status.dictation("requesting");
    this.#draw();
    let captured = false;
    let sendWhenReady = false;
    try {
      const recording = await capture(signal, (stop) => {
        this.#stop = (action) => {
          sendWhenReady = action === "send";
          stop();
          // Lock the choice while MediaRecorder delivers its final chunk.
          this.#stopRecording();
          this.#draw();
        };
        let seconds = 0;
        this.#recording = setInterval(() => {
          seconds += 1;
          this.#recordTime.textContent = clockText(seconds);
          if (seconds >= LIMIT_SECONDS) this.#stop?.("review");
        }, SECOND_MS);
        this.#status.dictation("recording");
        this.#draw();
      });
      if (signal.aborted) return;
      captured = true;
      this.#stopRecording();
      this.#status.dictation(
        sendWhenReady ? "transcribingToSend" : "transcribing",
      );
      this.#draw();
      const text = await transcribe(recording, signal);
      if (signal.aborted) return;
      if (!text) {
        this.#status.dictation("noSpeech");
        return;
      }
      this.#field.value = [this.#field.value.trimEnd(), text]
        .filter(Boolean)
        .join(" ");
      this.#status.dictation(null);
    } catch {
      if (!signal.aborted)
        this.#status.dictation(captured ? "speechError" : "micError");
      return;
    } finally {
      if (!signal.aborted) {
        this.#take = null;
        this.#stopRecording();
        this.#draw();
        this.#field.focus();
      }
    }
    if (sendWhenReady) this.#sendDraft();
  }

  #cancel(): void {
    this.#take?.abort();
    this.#take = null;
    this.#stopRecording();
    this.#status.dictation(null);
    this.#draw();
  }

  /** Locks the composer while the tutor replies. */
  setDisabled(isDisabled: boolean): void {
    this.#isDisabled = isDisabled;
    if (isDisabled) this.#cancel();
    else this.#draw();
  }

  #stopRecording(): void {
    this.#stop = null;
    if (this.#recording !== null) {
      clearInterval(this.#recording);
      this.#recording = null;
      this.#recordTime.textContent = clockText(0);
    }
  }

  #draw(): void {
    const isRecording = this.#recording !== null;
    this.form.classList.toggle("recording", isRecording);
    this.form.classList.toggle("disabled", this.#isDisabled);
    this.#field.disabled =
      this.#isDisabled || (this.#take !== null && !isRecording);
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
