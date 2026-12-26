// The one socket to the server. Page and chat frames come down, and what
// the student does goes up. It reconnects on its own, and the server sends
// every page and the chat again on each connect.
import { parseFrame, type ServerFrame, type StudentFrame } from "./protocol";

const FIRST_RETRY_MS = 250;
const LONGEST_RETRY_MS = 5000;
const RETRY_BUDGET_MS = 60_000;

/** Returns the address of the socket on the server this page came from. */
export function socketUrl(): string {
  const url = new URL("./ws", location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

export class Socket {
  readonly #url: string;
  readonly #onFrame: (frame: ServerFrame) => void;
  readonly #offline: (retry: (() => void) | null) => void;
  #socket: WebSocket | null = null;
  #retryMs = FIRST_RETRY_MS;
  #remainingMs = RETRY_BUDGET_MS;

  constructor(
    url: string,
    onFrame: (frame: ServerFrame) => void,
    offline: (retry: (() => void) | null) => void,
  ) {
    this.#url = url;
    this.#onFrame = onFrame;
    this.#offline = offline;
  }

  /** Opens the socket. A socket that closes is opened again after a wait. */
  connect(): void {
    if (this.#socket !== null) return;
    const socket = new WebSocket(this.#url);
    this.#socket = socket;
    socket.addEventListener("message", (event) => {
      if (this.#socket === socket) this.#receive(event.data);
    });
    socket.addEventListener("close", () => {
      if (this.#socket === socket) {
        this.#socket = null;
        this.#retry();
      }
    });
  }

  /**
   * Sends what the student did. Returns false when the socket is not open,
   * and then the frame is dropped: the server holds the state, so the page
   * shows what the server has once the socket is back.
   */
  send(frame: StudentFrame): boolean {
    if (this.#socket?.readyState !== WebSocket.OPEN) {
      console.warn(
        `the socket is closed, so a "${frame.type}" frame was dropped`,
      );
      return false;
    }
    this.#socket.send(JSON.stringify(frame));
    return true;
  }

  #receive(data: unknown): void {
    const parsed = parseFrame(data);
    if (!parsed.ok) {
      console.warn(`a frame from the server was dropped: ${parsed.problem}`);
      return;
    }
    // A frame means the server is well, so the next retry is quick again.
    this.#retryMs = FIRST_RETRY_MS;
    this.#remainingMs = RETRY_BUDGET_MS;
    this.#onFrame(parsed.frame);
  }

  #retry(): void {
    // Spread tabs out after a server restart. Only useful frames replenish
    // the automatic budget, so a host that opens and closes cannot spin.
    const wait = Math.ceil(this.#retryMs * (0.5 + Math.random() / 2));
    if (wait > this.#remainingMs) {
      this.#offline(() => {
        this.#offline(null);
        this.#remainingMs = RETRY_BUDGET_MS;
        this.#retryMs = FIRST_RETRY_MS;
        this.connect();
      });
      return;
    }
    this.#offline(null);
    this.#remainingMs -= wait;
    this.#retryMs = Math.min(this.#retryMs * 2, LONGEST_RETRY_MS);
    setTimeout(() => {
      this.connect();
    }, wait);
  }
}
