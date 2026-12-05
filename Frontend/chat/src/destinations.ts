/**
 * How long the destination of the last sent message is offered after the conversation filter
 * goes back to Everyone. A new message written within this window is usually to the same
 * person; an older destination should not be preselected as though it were a current intent.
 */
export const DESTINATION_MEMORY_MS = 5 * 60 * 1000;

/**
 * The recipients a fresh compose box starts with.
 *
 * A selected conversation names its person, and that is the destination regardless of what was
 * sent before. With Everyone showing, the last destination is offered while it is fresh; after
 * that the box starts empty. A timestamp in the future (the clock moved backwards) is not
 * trusted, so a stale destination cannot be resurrected by a clock change.
 */
export function default_recipients(
  selected: string,
  last_destination: readonly string[],
  last_destination_at: number,
  now: number,
): string[] {
  if (selected !== "") return [selected];
  const age = now - last_destination_at;
  if (age < 0 || age > DESTINATION_MEMORY_MS) return [];
  return [...last_destination];
}
