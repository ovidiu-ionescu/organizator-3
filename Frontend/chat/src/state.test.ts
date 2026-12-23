import { describe, expect, it } from "vitest";

import {
  first_unread_id,
  mark_own_read,
  reacted_with,
  read_summary,
  reply_label,
  reply_recipients,
  unread_ids,
  upsert_message,
} from "./state";
import type { ChatMessage } from "./types";

function message(overrides: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: 1,
    sender: { id: 1, name: "alice" },
    body: "hello",
    createdAt: 1000,
    editedAt: null,
    deleted: false,
    replyToId: null,
    replyTo: null,
    recipients: [{ id: 2, name: "bob", readAt: null }],
    reactions: [],
    attachments: [],
    ...overrides,
  };
}

describe("upsert_message", () => {
  it("keeps the history newest first and replaces the copy with the same id", () => {
    const first = message({ id: 1 });
    const second = message({ id: 2 });
    const edited = message({ id: 1, body: "edited" });

    const result = upsert_message([first, second], edited);
    expect(result.map((item) => item.id)).toEqual([2, 1]);
    expect(result[1]?.body).toBe("edited");
  });
});

describe("unread_ids", () => {
  it("names messages addressed to the reader that no receipt marks read", () => {
    const messages = [
      message({ id: 3, recipients: [{ id: 2, name: "bob", readAt: null }] }),
      message({
        id: 2,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: null }],
      }),
      message({
        id: 1,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: 5 }],
      }),
    ];
    expect(unread_ids(messages, "alice")).toEqual([2]);
  });

  it("does not mark a deleted message unread", () => {
    const messages = [
      message({
        id: 4,
        sender: { id: 2, name: "bob" },
        deleted: true,
        recipients: [{ id: 1, name: "alice", readAt: null }],
      }),
    ];
    expect(unread_ids(messages, "alice")).toEqual([]);
  });
});

describe("first_unread_id", () => {
  it("picks the oldest unread message, which is first in reading order", () => {
    const messages = [
      message({
        id: 5,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: null }],
      }),
      message({
        id: 4,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: 7 }],
      }),
      message({
        id: 3,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: null }],
      }),
    ];
    expect(first_unread_id(messages, "alice")).toBe(3);
  });

  it("answers null when everything has been read", () => {
    const messages = [
      message({
        id: 5,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: 7 }],
      }),
    ];
    expect(first_unread_id(messages, "alice")).toBeNull();
  });

  it("does not count the reader's own messages waiting on somebody else", () => {
    const messages = [
      message({
        id: 6,
        sender: { id: 1, name: "alice" },
        recipients: [{ id: 2, name: "bob", readAt: null }],
      }),
    ];
    expect(first_unread_id(messages, "alice")).toBeNull();
  });
});

describe("mark_own_read", () => {
  it("sets only the reader's receipt and says which messages changed", () => {
    const messages = [
      message({
        id: 2,
        sender: { id: 2, name: "bob" },
        recipients: [{ id: 1, name: "alice", readAt: null }],
      }),
      message({ id: 1, sender: { id: 2, name: "bob" }, recipients: [{ id: 1, name: "alice", readAt: 9 }] }),
    ];
    const marked = mark_own_read(messages, "alice", 1234);
    expect(marked.ids).toEqual([2]);
    expect(marked.messages[0]?.recipients[0]?.readAt).toBe(1234);
    expect(marked.messages[1]?.recipients[0]?.readAt).toBe(9);
  });
});

describe("read_summary", () => {
  it("says who has read and who has only been sent the message", () => {
    expect(
      read_summary(
        message({
          recipients: [
            { id: 2, name: "bob", readAt: 1 },
            { id: 3, name: "carol", readAt: null },
          ],
        }),
      ),
    ).toBe("Read by bob · sent to the others");
  });

  it("says when nobody has read it yet", () => {
    expect(read_summary(message())).toBe("Sent to bob");
  });
});

describe("reply_recipients", () => {
  it("addresses a received message back to its sender", () => {
    expect(reply_recipients(message({ sender: { id: 2, name: "bob" } }), "alice")).toEqual([
      "bob",
    ]);
  });

  it("keeps everyone a message of the reader's own went to, without the reader", () => {
    const sent = message({
      sender: { id: 1, name: "alice" },
      recipients: [
        { id: 1, name: "alice", readAt: 3 },
        { id: 2, name: "bob", readAt: null },
        { id: 3, name: "carol", readAt: null },
      ],
    });
    expect(reply_recipients(sent, "alice")).toEqual(["bob", "carol"]);
  });

  it("sorts and de-duplicates the people involved", () => {
    const messageTwice = message({
      sender: { id: 2, name: "bob" },
      recipients: [
        { id: 2, name: "bob", readAt: null },
        { id: 1, name: "alice", readAt: null },
      ],
    });
    expect(reply_recipients(messageTwice, "alice")).toEqual(["bob"]);
  });

  it("leaves a note to self with nobody to preselect", () => {
    const self = message({
      sender: { id: 1, name: "alice" },
      recipients: [{ id: 1, name: "alice", readAt: null }],
    });
    expect(reply_recipients(self, "alice")).toEqual([]);
  });
});

describe("reply_label", () => {
  it("names the sender of a message the reader received", () => {
    expect(reply_label(message({ sender: { id: 2, name: "bob" } }), "alice")).toBe("bob");
  });

  it("names the recipients of the reader's own message, not the reader", () => {
    const sent = message({
      sender: { id: 1, name: "alice" },
      recipients: [
        { id: 2, name: "bob", readAt: null },
        { id: 3, name: "carol", readAt: null },
      ],
    });
    expect(reply_label(sent, "alice")).toBe("your message to bob, carol");
  });

  it("does not pretend a note to self has a destination", () => {
    const self = message({
      sender: { id: 1, name: "alice" },
      recipients: [],
    });
    expect(reply_label(self, "alice")).toBe("your message");
  });
});

describe("reacted_with", () => {
  it("recognises the reader's own reaction among the others", () => {
    const reacted = message({
      reactions: [
        {
          emoji: "👍",
          users: [
            { id: 1, name: "alice" },
            { id: 2, name: "bob" },
          ],
        },
      ],
    });
    expect(reacted_with(reacted, "👍", "alice")).toBe(true);
    expect(reacted_with(reacted, "👍", "carol")).toBe(false);
    expect(reacted_with(reacted, "❤️", "alice")).toBe(false);
  });
});
