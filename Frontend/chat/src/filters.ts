import type { ChatMessage } from "./types";

export interface Filters {
  q: string;
  sender: string;
  recipient: string;
  with: string;
  /** A date from a `<input type="date">`, YYYY-MM-DD, or empty. */
  from: string;
  to: string;
}

export const empty_filters = (): Filters => ({
  q: "",
  sender: "",
  recipient: "",
  with: "",
  from: "",
  to: "",
});

export function filter_is_active(filters: Filters): boolean {
  return (
    filters.q.trim() !== "" ||
    filters.sender !== "" ||
    filters.recipient !== "" ||
    filters.with !== "" ||
    filters.from !== "" ||
    filters.to !== ""
  );
}

/** The query string the history endpoint reads. Empty fields are absent, not empty strings. */
export function message_query(filters: Filters, before_id?: number): string {
  const params = new URLSearchParams();
  const q = filters.q.trim();
  if (q !== "") params.set("q", q);
  if (filters.sender !== "") params.set("sender", filters.sender);
  if (filters.recipient !== "") params.set("recipient", filters.recipient);
  if (filters.with !== "") params.set("with", filters.with);
  if (filters.from !== "") {
    params.set("from", new Date(`${filters.from}T00:00:00`).toISOString());
  }
  if (filters.to !== "") {
    params.set("to", new Date(`${filters.to}T23:59:59.999`).toISOString());
  }
  if (before_id !== undefined) params.set("beforeId", String(before_id));
  const query = params.toString();
  return query === "" ? "" : `?${query}`;
}

/**
 * Whether a message that arrives over the socket belongs in the list currently on screen.
 * This is the same predicate the history endpoint applies, on the fields a browser has; a
 * recipient's own copy only names their receipt, which is exactly what the server lets them
 * filter by too.
 */
export function matches_filters(message: ChatMessage, filters: Filters): boolean {
  const q = filters.q.trim().toLowerCase();
  if (q !== "" && !message.body.toLowerCase().includes(q)) return false;
  if (filters.sender !== "" && message.sender.name !== filters.sender) return false;
  if (
    filters.recipient !== "" &&
    !message.recipients.some((recipient) => recipient.name === filters.recipient)
  ) {
    return false;
  }
  if (
    filters.with !== "" &&
    message.sender.name !== filters.with &&
    !message.recipients.some((recipient) => recipient.name === filters.with)
  ) {
    return false;
  }
  if (filters.from !== "") {
    const start = new Date(`${filters.from}T00:00:00`).getTime();
    if (message.createdAt < start) return false;
  }
  if (filters.to !== "") {
    const end = new Date(`${filters.to}T23:59:59.999`).getTime();
    if (message.createdAt > end) return false;
  }
  return true;
}
