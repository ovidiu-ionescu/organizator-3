/**
 * Console logging for the call.
 *
 * Everything carries the same prefix so the DevTools console can be filtered with `[videocall]`.
 * Lifecycle events are `info`; per-message and per-candidate details are `debug`, which the
 * console hides unless the level is set to Verbose. No SDP, ICE address, chat text, cookie or
 * TURN credential is ever logged — the logs say what happened, not the private contents.
 */

const prefix = "[videocall]";

export function log_info(message: string, ...details: unknown[]): void {
  console.info(prefix, message, ...details);
}

export function log_debug(message: string, ...details: unknown[]): void {
  console.debug(prefix, message, ...details);
}

export function log_warn(message: string, ...details: unknown[]): void {
  console.warn(prefix, message, ...details);
}

export function log_error(message: string, ...details: unknown[]): void {
  console.error(prefix, message, ...details);
}
