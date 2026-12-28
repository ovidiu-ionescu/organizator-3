/**
 * Message bodies are markdown and are rendered by the same wasm module the memo editor uses.
 * The module sanitises what it produces (ammonia), so the result is safe to put into innerHTML;
 * until it has loaded, callers show the text as written.
 */

// @ts-ignore -- the wasm package is copied into src/pkg by the build, and has no types beyond
// the generated .d.ts the script does not import directly.
import init, { process_markdown } from "./pkg/organizator_wasm.js";

let ready = false;
let loading: Promise<void> | undefined;

export async function load_markdown(): Promise<void> {
  loading ??= init().then(() => {
    ready = true;
  });
  await loading;
}

export function render_markdown(markdown: string): string | null {
  if (!ready) return null;
  return process_markdown(markdown, 0, window.location.origin);
}
