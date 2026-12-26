// AudioWorklet globals live in a different realm from the DOM.
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}
declare function registerProcessor(
  name: string,
  processor: typeof Microphone,
): void;

const FRAME = 960; // 40 ms at 24 kHz
const LIMIT = 120 * 24_000;

class Microphone extends AudioWorkletProcessor {
  readonly #buffer = new DataView(new ArrayBuffer(FRAME * 2));
  #count = 0;
  #remaining = LIMIT;

  constructor() {
    super();
    this.port.addEventListener("message", () => this.#finish(), { once: true });
    this.port.start();
  }

  process(inputs: Float32Array[][]): boolean {
    const mono = inputs[0]?.[0];
    if (mono && this.#remaining > 0) {
      for (const sample of mono) {
        const clipped = Math.max(-1, Math.min(1, sample));
        this.#buffer.setInt16(
          this.#count * 2,
          Math.round(clipped * 32767),
          true,
        );
        this.#count++;
        if (this.#count === FRAME) this.#emit();
        if (--this.#remaining === 0) {
          this.#finish();
          break;
        }
      }
    }
    return this.#remaining > 0;
  }

  #emit(): void {
    const pcm = this.#buffer.buffer.slice(0, this.#count * 2);
    this.port.postMessage(pcm, [pcm]);
    this.#count = 0;
  }

  #finish(): void {
    this.#remaining = 0;
    if (this.#count) this.#emit();
    // The port delivers this marker after every sample, even a partial frame.
    this.port.postMessage("flushed", []);
  }
}

registerProcessor("microphone", Microphone);
