import { log_debug, log_info, log_warn } from "./log";
import { parse_server_event } from "./types";
import type { ServerEvent } from "./types";

export type SocketHandlers = {
  on_event: (event: ServerEvent) => void;
  on_state: (connected: boolean) => void;
};

const RETRY_MS = 3000;
const PING_MS = 20000;

/**
 * The chat socket. Writes go through the REST API, where a status can be shown; this connection
 * only carries what happened elsewhere — new messages, edits, reactions and read receipts.
 *
 * Losing it is not fatal: the page keeps working on its REST calls and opens another socket
 * after a pause. Closing it on purpose is not a loss and is not retried.
 */
export class ChatSocket {
  private socket: WebSocket | null = null;
  private retry: number | null = null;
  private ping: number | null = null;
  private closed_on_purpose = false;
  private presence_listener: (() => void) | null = null;

  constructor(
    private readonly url: string,
    private readonly handlers: SocketHandlers,
  ) {}

  connect(): void {
    if (this.socket !== null) return;
    this.closed_on_purpose = false;
    if (this.presence_listener === null) {
      this.presence_listener = () => this.send_presence();
      document.addEventListener("visibilitychange", this.presence_listener);
    }
    log_debug("opening chat socket", { url: this.url });

    let socket: WebSocket;
    try {
      socket = new WebSocket(this.url);
    } catch (error) {
      log_warn("could not open the chat socket", error);
      this.schedule_reconnect();
      return;
    }
    this.socket = socket;

    socket.onopen = () => {
      log_info("chat socket open");
      this.handlers.on_state(true);
      // The server uses this to decide whether a push notification is needed: a page on screen
      // is already showing the message.
      this.send_presence();
      this.ping = window.setInterval(() => {
        if (socket.readyState === WebSocket.OPEN) {
          socket.send(JSON.stringify({ type: "ping" }));
        }
      }, PING_MS);
    };

    socket.onmessage = (message) => {
      if (typeof message.data !== "string") return;
      const event = parse_server_event(message.data);
      if (event === null) {
        log_warn("ignored a chat frame this page does not understand", {
          bytes: message.data.length,
        });
        return;
      }
      this.handlers.on_event(event);
    };

    socket.onclose = (event) => {
      this.stop_timers();
      this.socket = null;
      log_debug("chat socket closed", {
        code: event.code,
        reason: event.reason,
        on_purpose: this.closed_on_purpose,
      });
      if (this.closed_on_purpose) return;
      this.handlers.on_state(false);
      this.schedule_reconnect();
    };

    socket.onerror = () => {
      // onclose follows; the retry belongs there, so a refused handshake is not retried twice.
      log_warn("chat socket error");
    };
  }

  close(): void {
    this.closed_on_purpose = true;
    this.stop_timers();
    if (this.presence_listener !== null) {
      document.removeEventListener("visibilitychange", this.presence_listener);
      this.presence_listener = null;
    }
    this.socket?.close(1000, "Leaving the chat");
    this.socket = null;
  }

  private send_presence(): void {
    if (this.socket !== null && this.socket.readyState === WebSocket.OPEN) {
      this.socket.send(
        JSON.stringify({
          type: "presence",
          visible: document.visibilityState === "visible",
        }),
      );
    }
  }

  private schedule_reconnect(): void {
    if (this.retry !== null) return;
    this.retry = window.setTimeout(() => {
      this.retry = null;
      this.connect();
    }, RETRY_MS);
  }

  private stop_timers(): void {
    if (this.ping !== null) window.clearInterval(this.ping);
    if (this.retry !== null) window.clearTimeout(this.retry);
    this.ping = null;
    this.retry = null;
  }
}

export function socket_url(): string {
  const scheme = window.location.protocol === "https:" ? "wss" : "ws";
  return `${scheme}://${window.location.host}/chat/ws`;
}
