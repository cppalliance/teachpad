import { z } from "zod";

const eventSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("ready") }),
  z.object({
    type: z.literal("hypothesis"),
    revision: z.number().int().nonnegative(),
    stable: z.string(),
    tentative: z.string(),
  }),
  z.object({ type: z.literal("final"), text: z.string() }),
  z.object({ type: z.literal("error") }),
]);

interface Listener {
  requesting(): void;
  started(stop: () => void): void;
  stopped(): void;
  level(value: number): void;
  preview(stable: string, tentative: string): void;
}

export class MicrophoneError extends Error {}

// RMS over one 40 ms frame, scaled logarithmically for quiet voices.
function level(frame: ArrayBuffer): number {
  const pcm = new DataView(frame);
  let sum = 0;
  for (let i = 0; i < pcm.byteLength; i += 2) {
    sum += (pcm.getInt16(i, true) / 32768) ** 2;
  }
  const rms = Math.sqrt(sum / (pcm.byteLength / 2));
  return Math.min(1, Math.max(0, 1 + Math.log10(rms) / 3));
}

/** One socket, graph and final result per recording. A close never retries. */
export async function dictate(
  signal: AbortSignal,
  listener: Listener,
): Promise<string> {
  const socket = new window.WebSocket("/speech/live");
  let context: AudioContext | undefined;
  let stream: MediaStream | undefined;
  let node: AudioWorkletNode | undefined;
  let flushTimer: ReturnType<typeof setTimeout> | undefined;
  let limit: ReturnType<typeof setTimeout> | undefined;
  let phase:
    "loading" | "opening" | "recording" | "flushing" | "committed" | "closed" =
    "loading";
  let revision = -1;

  function release(): void {
    clearTimeout(flushTimer);
    clearTimeout(limit);
    node?.port.close();
    node?.disconnect();
    node = undefined;
    for (const track of stream?.getTracks() ?? []) track.stop();
    stream = undefined;
    void context?.close().catch(() => {});
    context = undefined;
  }

  try {
    return await new Promise<string>((resolve, reject) => {
      const fail = (): void => reject(new Error("Speech stream failed"));
      const micError = (): void => reject(new MicrophoneError());
      signal.addEventListener("abort", fail, { once: true });
      socket.addEventListener("close", fail);
      socket.addEventListener("error", fail);

      function stop(): void {
        if (phase !== "recording") return;
        phase = "flushing";
        listener.stopped();
        flushTimer = setTimeout(micError, 2000);
        node?.port.postMessage("flush", []);
      }

      function audio({ data }: MessageEvent<unknown>): void {
        if (signal.aborted) return;
        if (phase !== "recording" && phase !== "flushing") return;
        if (
          socket.readyState !== WebSocket.OPEN ||
          socket.bufferedAmount > 240_000
        ) {
          fail();
          return;
        }
        if (data === "flushed") {
          if (phase === "recording") listener.stopped();
          phase = "committed";
          release();
          socket.send("commit");
        } else if (data instanceof ArrayBuffer) {
          socket.send(data);
          if (phase === "recording") listener.level(level(data));
        } else {
          micError();
        }
      }

      async function open(): Promise<void> {
        listener.requesting();
        const device = await navigator.mediaDevices.getUserMedia({
          audio: true,
        });
        if (signal.aborted || phase !== "opening") {
          for (const track of device.getTracks()) track.stop();
          return;
        }
        stream = device;
        for (const track of device.getTracks())
          track.addEventListener("ended", micError);
        const graph = new window.AudioContext({ sampleRate: 24_000 });
        context = graph;
        await graph.audioWorklet.addModule("/microphone.js");
        if (phase !== "opening" || signal.aborted) return;
        await graph.resume();
        if (phase !== "opening" || signal.aborted) return;
        node = new window.AudioWorkletNode(graph, "microphone", {
          channelCount: 1,
          channelCountMode: "explicit",
        });
        node.port.addEventListener("message", audio);
        node.port.start();
        node.addEventListener("processorerror", micError);
        // The processor writes no output, so this graph never plays the mic.
        graph.createMediaStreamSource(device).connect(node);
        node.connect(graph.destination);
        phase = "recording";
        limit = setTimeout(stop, 120_000);
        listener.started(stop);
      }

      socket.addEventListener("message", ({ data }: MessageEvent<unknown>) => {
        if (phase === "closed" || signal.aborted) return;
        try {
          if (typeof data !== "string") return fail();
          const event = eventSchema.parse(JSON.parse(data));
          if (event.type === "ready" && phase === "loading") {
            phase = "opening";
            void open().catch(micError);
          } else if (
            event.type === "hypothesis" &&
            phase !== "loading" &&
            phase !== "opening"
          ) {
            if (event.revision <= revision) return;
            revision = event.revision;
            listener.preview(event.stable, event.tentative);
          } else if (event.type === "final" && phase === "committed") {
            resolve(event.text.trim());
          } else {
            fail();
          }
        } catch {
          fail();
        }
      });
    });
  } finally {
    phase = "closed";
    release();
    socket.close();
  }
}
