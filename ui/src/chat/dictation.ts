// Capture stays local to this window. Only a stopped take goes to the
// loopback speech route. The caller owns cancellation and the draft.
const RATE = 16_000;

export async function capture(
  signal: AbortSignal,
  started: (stop: () => void) => void,
): Promise<Blob> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
  try {
    signal.throwIfAborted();
    const recorder = new window.MediaRecorder(stream);
    return await new Promise<Blob>((resolve, reject) => {
      const parts: Blob[] = [];
      const stop = (): void => {
        if (recorder.state !== "inactive") recorder.stop();
      };
      signal.addEventListener("abort", stop, { once: true });
      recorder.addEventListener("dataavailable", ({ data }) =>
        parts.push(data),
      );
      recorder.addEventListener("error", () =>
        reject(new Error("Recording failed")),
      );
      recorder.addEventListener("stop", () =>
        resolve(new Blob(parts, { type: recorder.mimeType })),
      );
      recorder.start();
      started(stop);
    });
  } finally {
    for (const track of stream.getTracks()) track.stop();
  }
}

// MediaRecorder picks a browser-specific codec. Decode at the engine's
// sample rate and mix the channels before writing a mono PCM16 WAV.
async function wav(recording: Blob): Promise<ArrayBuffer | null> {
  const context = new window.OfflineAudioContext(1, 1, RATE);
  const audio = await context.decodeAudioData(await recording.arrayBuffer());
  const mono = new Float32Array(audio.length);
  for (let i = 0; i < audio.numberOfChannels; i++) {
    const channel = audio.getChannelData(i);
    for (const [index, sample] of channel.entries()) {
      mono[index] = (mono[index] ?? 0) + sample / audio.numberOfChannels;
    }
  }
  if (!mono.some((sample) => Math.abs(sample) > 0.001)) return null;
  const bytes = new ArrayBuffer(44 + mono.length * 2);
  const view = new DataView(bytes);
  const tag = (offset: number, value: string): void => {
    new Uint8Array(bytes, offset, value.length).set(
      new TextEncoder().encode(value),
    );
  };
  tag(0, "RIFF");
  view.setUint32(4, bytes.byteLength - 8, true);
  tag(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, RATE, true);
  view.setUint32(28, RATE * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  tag(36, "data");
  view.setUint32(40, mono.length * 2, true);
  for (const [index, sample] of mono.entries()) {
    const value = Math.min(1, Math.max(-1, sample));
    view.setInt16(44 + index * 2, Math.round(value * 32767), true);
  }
  return bytes;
}

export async function transcribe(
  recording: Blob,
  signal: AbortSignal,
): Promise<string> {
  if (recording.size === 0) return "";
  const body = await wav(recording);
  if (body === null) return "";
  signal.throwIfAborted();
  const response = await window.fetch("/speech", {
    method: "POST",
    headers: { "Content-Type": "audio/wav" },
    body,
    signal,
  });
  if (!response.ok) throw new Error("Speech service unavailable");
  const result: unknown = await response.json();
  if (
    typeof result !== "object" ||
    !result ||
    !("text" in result) ||
    typeof result.text !== "string"
  ) {
    throw new Error("Invalid transcript");
  }
  return result.text.trim();
}
