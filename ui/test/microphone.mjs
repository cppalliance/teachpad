import assert from "node:assert/strict";
import { test } from "node:test";

// Run the built processor with just the two globals an AudioWorklet provides.
let Processor;
globalThis.AudioWorkletProcessor = class {
  port = new EventTarget();
  frames = [];
  constructor() {
    this.port.start = () => {};
    this.port.postMessage = (frame) => this.frames.push(frame);
  }
};
globalThis.registerProcessor = (name, implementation) => {
  assert.equal(name, "microphone");
  Processor = implementation;
};
await import("../dist/microphone.js");

test("flush delivers the last partial PCM frame before the end marker", () => {
  const mic = new Processor();
  const samples = new Float32Array(962);
  samples.set([1, -0.5], 960);
  assert.equal(mic.process([[samples]]), true);
  assert.equal(mic.frames.length, 1);
  assert.equal(mic.frames[0].byteLength, 1920);
  mic.port.dispatchEvent(new Event("message"));
  assert.equal(mic.process([[samples]]), false);
  assert.equal(mic.frames.length, 3);
  assert.deepEqual([...new Uint8Array(mic.frames[1])], [255, 127, 1, 192]);
  assert.equal(mic.frames[2], "flushed");
});

test("capture stops at the server's exact two-minute limit", () => {
  const mic = new Processor();
  const samples = new Float32Array(120 * 24_000 + 128);
  assert.equal(mic.process([[samples]]), false);
  assert.equal(mic.frames.pop(), "flushed");
  assert.equal(
    mic.frames.reduce((n, frame) => n + frame.byteLength, 0),
    120 * 24_000 * 2,
  );
});
