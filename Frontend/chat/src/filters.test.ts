import { describe, expect, it } from "vitest";

import { empty_filters, filter_is_active, matches_filters, message_query } from "./filters";
import type { Filters } from "./filters";
import type { ChatMessage } from "./types";

function message(overrides: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: 1,
    sender: { id: 1, name: "alice" },
    body: "Hello there",
    createdAt: Date.UTC(2026, 0, 15, 12, 0, 0),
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

describe("message_query", () => {
  it("is empty when no filter is set", () => {
    expect(message_query(empty_filters())).toBe("");
    expect(filter_is_active(empty_filters())).toBe(false);
  });

  it("carries the text, people and page it was given", () => {
    const filters: Filters = {
      ...empty_filters(),
      q: "  report ",
      sender: "alice",
      recipient: "bob",
      with: "carol",
    };
    const params = new URLSearchParams(message_query(filters, 42));
    expect(params.get("q")).toBe("report");
    expect(params.get("sender")).toBe("alice");
    expect(params.get("recipient")).toBe("bob");
    expect(params.get("with")).toBe("carol");
    expect(params.get("beforeId")).toBe("42");
    expect(filter_is_active(filters)).toBe(true);
  });

  it("turns the date inputs into the ends of their local days", () => {
    const filters: Filters = { ...empty_filters(), from: "2026-01-01", to: "2026-01-31" };
    const params = new URLSearchParams(message_query(filters));
    expect(params.get("from")).toBe(
      new Date("2026-01-01T00:00:00").toISOString(),
    );
    expect(params.get("to")).toBe(
      new Date("2026-01-31T23:59:59.999").toISOString(),
    );
  });
});

describe("matches_filters", () => {
  it("accepts a message that satisfies every field", () => {
    const filters: Filters = {
      ...empty_filters(),
      q: "hello",
      sender: "alice",
      recipient: "bob",
      with: "bob",
      from: "2026-01-15",
      to: "2026-01-15",
    };
    expect(matches_filters(message(), filters)).toBe(true);
  });

  it("rejects a body that does not contain the words", () => {
    const filters: Filters = { ...empty_filters(), q: "invoice" };
    expect(matches_filters(message(), filters)).toBe(false);
  });

  it("rejects someone who is neither the sender nor a recipient", () => {
    const filters: Filters = { ...empty_filters(), with: "carol" };
    expect(matches_filters(message(), filters)).toBe(false);
  });

  it("rejects a message outside the date range", () => {
    const filters: Filters = { ...empty_filters(), from: "2026-02-01" };
    expect(matches_filters(message(), filters)).toBe(false);
  });
});
