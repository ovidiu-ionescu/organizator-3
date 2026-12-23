import type { ChatMessage, Recipient } from "./types";

/**
 * Insert a message or replace the copy held under the same id. Newest first, by the database id:
 * the history is ordered that way, and an edit or a read receipt keeps its place.
 */
export function upsert_message(messages: ChatMessage[], message: ChatMessage): ChatMessage[] {
  const next = messages.filter((existing) => existing.id !== message.id);
  next.push(message);
  next.sort((left, right) => right.id - left.id);
  return next;
}

/** The ids of messages addressed to the reader that have not been marked read yet. */
export function unread_ids(messages: ChatMessage[], selfName: string): number[] {
  return messages
    .filter(
      (message) =>
        !message.deleted &&
        message.sender.name !== selfName &&
        message.recipients.some(
          (recipient) => recipient.name === selfName && recipient.readAt === null,
        ),
    )
    .map((message) => message.id);
}

/**
 * The first unread message in reading order — the oldest one the reader has not seen yet.
 * `messages` is newest first, so that is the last id `unread_ids` names.
 */
export function first_unread_id(
  messages: ChatMessage[],
  selfName: string,
): number | null {
  const unread = unread_ids(messages, selfName);
  return unread.length === 0 ? null : unread[unread.length - 1]!;
}

/**
 * Mark the reader's own receipt locally, so the badge clears before the server's broadcast
 * comes back. Returns the messages and the ids that actually changed.
 */
export function mark_own_read(
  messages: ChatMessage[],
  selfName: string,
  at: number,
): { messages: ChatMessage[]; ids: number[] } {
  const ids: number[] = [];
  const next = messages.map((message) => {
    let changed = false;
    const recipients: Recipient[] = message.recipients.map((recipient) => {
      if (recipient.name === selfName && recipient.readAt === null) {
        changed = true;
        return { ...recipient, readAt: at };
      }
      return recipient;
    });
    if (!changed) return message;
    ids.push(message.id);
    return { ...message, recipients };
  });
  return { messages: next, ids };
}

/** Who a sender's message is waiting on, in the words the row shows. */
export function read_summary(message: ChatMessage): string {
  if (message.recipients.length === 0) return "";
  const read = message.recipients.filter((recipient) => recipient.readAt !== null);
  if (read.length === 0) {
    return `Sent to ${message.recipients.map((recipient) => recipient.name).join(", ")}`;
  }
  if (read.length === message.recipients.length) {
    return `Read by ${read.map((recipient) => recipient.name).join(", ")}`;
  }
  return `Read by ${read.map((recipient) => recipient.name).join(", ")} · sent to the others`;
}

/**
 * Who a reply starts out addressed to: everyone the original message involved, except the
 * reader. For a message the reader sent, `recipients` holds everyone it went to; for one they
 * received, the row names only their own receipt (RLS keeps the other recipients private), so
 * the original sender is the person a reply goes back to.
 */
export function reply_recipients(message: ChatMessage, self_name: string): string[] {
  const targets = new Set<string>();
  if (message.sender.name !== self_name) targets.add(message.sender.name);
  for (const recipient of message.recipients) {
    if (recipient.name !== self_name) targets.add(recipient.name);
  }
  return [...targets].sort();
}

/**
 * What the reply banner calls the thing being answered. For somebody else's message that is
 * their name; for one the reader sent it names the people it went to, because "Replying to
 * alice" on Alice's own message reads as though the reply were addressed to her.
 */
export function reply_label(message: ChatMessage, self_name: string): string {
  if (message.sender.name !== self_name) return message.sender.name;
  const targets = reply_recipients(message, self_name);
  return targets.length === 0 ? "your message" : `your message to ${targets.join(", ")}`;
}

/** Whether this reader already reacted with the emoji. */
export function reacted_with(message: ChatMessage, emoji: string, selfName: string): boolean {
  return message.reactions.some(
    (reaction) =>
      reaction.emoji === emoji &&
      reaction.users.some((user) => user.name === selfName),
  );
}
