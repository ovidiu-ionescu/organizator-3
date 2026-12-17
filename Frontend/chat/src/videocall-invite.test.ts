import { describe, expect, it } from "vitest";

import { videocall_invite } from "./videocall-invite";

describe("videocall_invite", () => {
  const room = "123e4567-e89b-42d3-a456-426614174000";

  it("makes the sentence a markdown link to the room", () => {
    expect(videocall_invite(room, "https://organizator.ro")).toBe(
      `[Join me in this videocall room](https://organizator.ro/videocall/?room=${room})`,
    );
  });

  it("does not double the slash when the origin ends with one", () => {
    expect(videocall_invite(room, "https://organizator.ro/")).toBe(
      `[Join me in this videocall room](https://organizator.ro/videocall/?room=${room})`,
    );
  });

  it("encodes the room id in the link", () => {
    expect(videocall_invite("a b", "https://example.test")).toBe(
      "[Join me in this videocall room](https://example.test/videocall/?room=a%20b)",
    );
  });
});
