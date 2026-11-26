import { log_debug, log_info, log_warn } from "./log";
import { encode_client_message, parse_server_message } from "./protocol";
import type { ClientMessage, ServerMessage } from "./protocol";

export type SignalingHandlers = {
  on_message: (message: ServerMessage) => void;
  /** Whether the socket had opened before it closed, and why it closed. */
  on_close: (was_open: boolean, code: number, reason: string) => void;
};

/**
 * The WebSocket to the signaling service.
 *
 * One socket carries everything about a room: the participant list, the SDP offers and answers,
 * the ICE candidates, the chat. Media does not come through here — the service never sees it.
 *
 * Closing on purpose is not a connection loss, so it is not reported as one. Anything else is:
 * the caller decides whether to reconnect, and the page has the same room and the same cookie,
 * so reconnecting is just opening the socket again.
 */
export class Signaling {
  private socket: WebSocket | null = null;
  private opened = false;
  private closed_on_purpose = false;

  constructor(
    private readonly url: string,
    private readonly handlers: SignalingHandlers,
  ) {}

  connect(): void {
    log_debug("opening signaling socket", { url: this.url });
    const socket = new WebSocket(this.url);
    this.socket = socket;
    this.opened = false;
    this.closed_on_purpose = false;

    socket.onopen = () => {
      this.opened = true;
      log_info("signaling socket open");
    };

    socket.onmessage = (event) => {
      if (typeof event.data !== "string") {
        log_warn("ignored a non-text signaling frame", { type: typeof event.data });
        return;
      }
      const message = parse_server_message(event.data);
      if (message !== null) {
        this.handlers.on_message(message);
      } else {
        log_warn("ignored an unreadable signaling frame", { bytes: event.data.length });
      }
    };

    socket.onclose = (event) => {
      this.socket = null;
      if (this.closed_on_purpose) {
        log_debug("signaling socket closed on purpose");
        this.closed_on_purpose = false;
        return;
      }
      log_debug("signaling socket closed", {
        was_open: this.opened,
        code: event.code,
        reason: event.reason,
      });
      this.handlers.on_close(this.opened, event.code, event.reason);
    };
  }

  send(message: ClientMessage): boolean {
    if (this.socket === null || this.socket.readyState !== WebSocket.OPEN) {
      log_debug("signaling send skipped; socket not open", { type: message.type });
      return false;
    }
    this.socket.send(encode_client_message(message));
    return true;
  }

  close(): void {
    this.closed_on_purpose = true;
    this.socket?.close(1000, "Leaving the call");
    this.socket = null;
  }
}
