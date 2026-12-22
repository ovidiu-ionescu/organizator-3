import { message_query } from "./filters";
import type { Filters } from "./filters";
import type {
  ChatMessage,
  Contact,
  NotificationFrequency,
  NotificationMethod,
  Preferences,
} from "./types";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

async function request(path: string, init: RequestInit = {}): Promise<Response> {
  const response = await fetch(path, { credentials: "include", ...init });
  if (response.ok) return response;

  let message = `The chat service answered ${response.status}.`;
  try {
    const type = response.headers.get("content-type") ?? "";
    if (type.includes("application/json")) {
      const body: unknown = await response.json();
      if (
        typeof body === "object" &&
        body !== null &&
        "error" in body &&
        typeof (body as { error: unknown }).error === "string"
      ) {
        message = (body as { error: string }).error;
      }
    } else {
      const text = (await response.text()).trim();
      if (text !== "") message = text;
    }
  } catch {
    // The status still says what happened; the body was not readable.
  }
  throw new ApiError(response.status, message);
}

async function json<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await request(path, init);
  const text = await response.text();
  try {
    return JSON.parse(text) as T;
  } catch {
    // A 2xx with a page in it means the request reached a static server instead of the chat
    // service — usually a missing nginx `location /chat/api/`. Firefox words the raw parse
    // failure as "JSON.parse: unexpected character...", which tells the reader nothing.
    const type = response.headers.get("content-type") ?? "no content type";
    throw new ApiError(
      response.status,
      `The chat API answered ${path} with ${type}, not JSON. Check that nginx sends /chat/api/ to the chat service.`,
    );
  }
}

export async function fetch_contacts(): Promise<Contact[]> {
  const body = await json<{ contacts: Contact[] }>("/chat/api/contacts");
  return body.contacts;
}

/** Add or remove one contact from the reader's favourites. */
export async function set_favourite(name: string, favourite: boolean): Promise<void> {
  await request(`/chat/api/contacts/${encodeURIComponent(name)}/favourite`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ favourite }),
  });
}

export interface PushSubscriptionPayload {
  endpoint: string;
  keys: { p256dh: string; auth: string };
}

/** The VAPID key this deployment signs pushes with. */
export async function fetch_push_key(): Promise<string> {
  const body = await json<{ publicKey: string }>("/chat/api/push/key");
  return body.publicKey;
}

/** Register this browser so the service can push a notification while the page is closed. */
export async function save_push_subscription(
  subscription: PushSubscriptionPayload,
): Promise<void> {
  await request("/chat/api/push/subscription", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(subscription),
  });
}

/** Forget an endpoint this browser has dropped. */
export async function forget_push_subscription(endpoint: string): Promise<void> {
  await request("/chat/api/push/subscription", {
    method: "DELETE",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ endpoint }),
  });
}

export async function fetch_messages(
  filters: Filters,
  before_id?: number,
): Promise<ChatMessage[]> {
  const body = await json<{ messages: ChatMessage[] }>(
    `/chat/api/messages${message_query(filters, before_id)}`,
  );
  return body.messages;
}

export async function send_message(
  body: string,
  recipients: string[],
  reply_to_id: number | null,
): Promise<ChatMessage> {
  return json<ChatMessage>("/chat/api/messages", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ body, recipients, replyToId: reply_to_id }),
  });
}

export async function fetch_message(id: number): Promise<ChatMessage> {
  return json<ChatMessage>(`/chat/api/messages/${id}`);
}

export async function edit_message(id: number, body: string): Promise<ChatMessage> {
  return json<ChatMessage>(`/chat/api/messages/${id}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ body }),
  });
}

export async function delete_message(id: number): Promise<ChatMessage> {
  return json<ChatMessage>(`/chat/api/messages/${id}`, { method: "DELETE" });
}

export async function mark_read(ids: number[]): Promise<void> {
  await request("/chat/api/messages/read", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ ids }),
  });
}

export async function add_reaction(id: number, emoji: string): Promise<ChatMessage> {
  return json<ChatMessage>(`/chat/api/messages/${id}/reactions`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ emoji }),
  });
}

export async function remove_reaction(id: number, emoji: string): Promise<ChatMessage> {
  return json<ChatMessage>(
    `/chat/api/messages/${id}/reactions/${encodeURIComponent(emoji)}`,
    { method: "DELETE" },
  );
}

export async function upload_attachment(id: number, file: File): Promise<ChatMessage> {
  const form = new FormData();
  form.append("file", file, file.name);
  return json<ChatMessage>(`/chat/api/messages/${id}/attachments`, {
    method: "POST",
    body: form,
  });
}

export async function fetch_preferences(): Promise<Preferences> {
  return json<Preferences>("/chat/api/preferences");
}

export async function save_preferences(
  method: NotificationMethod,
  frequency: NotificationFrequency,
  email: string | null,
): Promise<Preferences> {
  return json<Preferences>("/chat/api/preferences", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ method, frequency, email }),
  });
}

/** Mute notifications for `minutes`, adding to the current mute when it is still active. */
export async function mute_notifications(minutes: number): Promise<Preferences> {
  return json<Preferences>("/chat/api/mute", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ minutes }),
  });
}

/** End a mute immediately. */
export async function unmute_notifications(): Promise<Preferences> {
  return json<Preferences>("/chat/api/mute", { method: "DELETE" });
}

/** The image or file the attachment row points at. Same-origin, so the cookie rides along. */
export function media_url(id: string): string {
  return `/chat/api/media/${encodeURIComponent(id)}`;
}
