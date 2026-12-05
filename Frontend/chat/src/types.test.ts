import { describe, expect, it } from "vitest";

import { parse_server_event } from "./types";

const message = {
  id: 1,
  sender: { id: 1, name: "alice" },
  body: "hello",
  createdAt: 1000,
  editedAt: null,
  deleted: false,
  replyToId: null,
  replyTo: null,
  recipients: [{ id: 2, name: "bob", readAt: null }],
  reactions: [{ emoji: "👍", users: [{ id: 2, name: "bob" }] }],
  attachments: [
    {
      id: "018f5f0e-1111-7abc-8def-0123456789ab",
      filename: "photo.png",
      mimeType: "image/png",
      sizeBytes: 123,
    },
  ],
};

describe("parse_server_event", () => {
  it("reads the three server frames", () => {
    expect(parse_server_event('{"type":"ready","user":{"name":"alice"}}')).toEqual({
      type: "ready",
      user: { name: "alice" },
    });
    expect(parse_server_event(JSON.stringify({ type: "message", message }))).toEqual({
      type: "message",
      message,
    });
    expect(parse_server_event(JSON.stringify({ type: "notification", message }))).toEqual({
      type: "notification",
      message,
    });
    expect(parse_server_event('{"type":"pong"}')).toEqual({ type: "pong" });
  });

  it("rejects frames it does not understand", () => {
    expect(parse_server_event("not json")).toBeNull();
    expect(parse_server_event('{"type":"something-else"}')).toBeNull();
    expect(parse_server_event('{"type":"message"}')).toBeNull();
    expect(
      parse_server_event(
        JSON.stringify({ type: "message", message: { ...message, recipients: null } }),
      ),
    ).toBeNull();
    expect(
      parse_server_event(
        JSON.stringify({ type: "message", message: { ...message, sender: { id: "1" } } }),
      ),
    ).toBeNull();
  });

  it("reads a reply quote that carries the parent's attachments", () => {
    const reply = {
      ...message,
      replyToId: 1,
      replyTo: {
        id: 1,
        sender: "bob",
        body: "",
        deleted: false,
        attachments: message.attachments,
      },
    };
    expect(parse_server_event(JSON.stringify({ type: "message", message: reply }))).not.toBeNull();
  });
});
