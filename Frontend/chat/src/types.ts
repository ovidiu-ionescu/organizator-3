/**
 * The wire shapes. They mirror the JSON the chat service builds in SQL and sends over its
 * WebSocket; nothing in the page invents a field the server does not send.
 */

export interface UserRef {
  id: number;
  name: string;
}

export interface Recipient {
  id: number;
  name: string;
  readAt: number | null;
}

export interface Reaction {
  emoji: string;
  users: UserRef[];
}

export interface Attachment {
  id: string;
  filename: string;
  mimeType: string;
  sizeBytes: number;
}

export interface ReplyRef {
  id: number;
  sender: string;
  body: string;
  deleted: boolean;
  /** The parent's files, so an image-only original can be shown in the quote. */
  attachments?: Attachment[];
}

export interface ChatMessage {
  id: number;
  sender: UserRef;
  body: string;
  createdAt: number;
  editedAt: number | null;
  deleted: boolean;
  replyToId: number | null;
  replyTo: ReplyRef | null;
  recipients: Recipient[];
  reactions: Reaction[];
  attachments: Attachment[];
}

export interface Contact {
  id: number;
  name: string;
  /** Whether the reader keeps this person in the shorter contacts list. */
  favourite: boolean;
}

export type NotificationMethod = "none" | "web" | "email";
export type NotificationFrequency = "instant" | "off";

export interface Preferences {
  method: NotificationMethod;
  frequency: NotificationFrequency;
  email: string | null;
  /** Epoch milliseconds when the mute ends, or null when notifications are not muted. */
  mutedUntil: number | null;
}

export type ServerEvent =
  | { type: "ready"; user: { name: string } }
  | { type: "message"; message: ChatMessage }
  | { type: "notification"; message: ChatMessage }
  | { type: "pong" };

const is_object = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;

const is_string = (value: unknown): value is string => typeof value === "string";

const is_number = (value: unknown): value is number =>
  typeof value === "number" && Number.isFinite(value);

function is_user(value: unknown): value is UserRef {
  return is_object(value) && is_number(value.id) && is_string(value.name);
}

function is_recipient(value: unknown): value is Recipient {
  return (
    is_object(value) &&
    is_number(value.id) &&
    is_string(value.name) &&
    (value.readAt === null || is_number(value.readAt))
  );
}

function is_reaction(value: unknown): value is Reaction {
  return (
    is_object(value) &&
    is_string(value.emoji) &&
    Array.isArray(value.users) &&
    value.users.every(is_user)
  );
}

function is_attachment(value: unknown): value is Attachment {
  return (
    is_object(value) &&
    is_string(value.id) &&
    is_string(value.filename) &&
    is_string(value.mimeType) &&
    is_number(value.sizeBytes)
  );
}

function is_reply(value: unknown): value is ReplyRef {
  return (
    value === null ||
    (is_object(value) &&
      is_number(value.id) &&
      is_string(value.sender) &&
      is_string(value.body) &&
      typeof value.deleted === "boolean" &&
      (value.attachments === undefined ||
        (Array.isArray(value.attachments) &&
          value.attachments.every(is_attachment))))
  );
}

export function is_chat_message(value: unknown): value is ChatMessage {
  return (
    is_object(value) &&
    is_number(value.id) &&
    is_user(value.sender) &&
    is_string(value.body) &&
    is_number(value.createdAt) &&
    (value.editedAt === null || is_number(value.editedAt)) &&
    typeof value.deleted === "boolean" &&
    (value.replyToId === null || is_number(value.replyToId)) &&
    is_reply(value.replyTo) &&
    Array.isArray(value.recipients) &&
    value.recipients.every(is_recipient) &&
    Array.isArray(value.reactions) &&
    value.reactions.every(is_reaction) &&
    Array.isArray(value.attachments) &&
    value.attachments.every(is_attachment)
  );
}

export function parse_server_event(text: string): ServerEvent | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (!is_object(value) || !is_string(value.type)) return null;

  switch (value.type) {
    case "ready":
      return is_object(value.user) && is_string(value.user.name)
        ? { type: "ready", user: { name: value.user.name } }
        : null;
    case "message":
    case "notification":
      return is_chat_message(value.message)
        ? { type: value.type, message: value.message }
        : null;
    case "pong":
      return { type: "pong" };
    default:
      return null;
  }
}
