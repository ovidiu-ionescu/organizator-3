function stamp(): string {
  return new Date().toISOString();
}

export function log_debug(message: string, detail?: unknown): void {
  if (detail === undefined) console.debug(`[chat] ${stamp()} ${message}`);
  else console.debug(`[chat] ${stamp()} ${message}`, detail);
}

export function log_info(message: string, detail?: unknown): void {
  if (detail === undefined) console.info(`[chat] ${stamp()} ${message}`);
  else console.info(`[chat] ${stamp()} ${message}`, detail);
}

export function log_warn(message: string, detail?: unknown): void {
  if (detail === undefined) console.warn(`[chat] ${stamp()} ${message}`);
  else console.warn(`[chat] ${stamp()} ${message}`, detail);
}

export function log_error(message: string, detail?: unknown): void {
  if (detail === undefined) console.error(`[chat] ${stamp()} ${message}`);
  else console.error(`[chat] ${stamp()} ${message}`, detail);
}
