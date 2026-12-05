import { describe, expect, it } from "vitest";

import { DESTINATION_MEMORY_MS, default_recipients } from "./destinations";

describe("default_recipients", () => {
  const now = 1_000_000_000;

  it("uses the selected conversation above everything else", () => {
    expect(default_recipients("alice", ["bob"], now - 1000, now)).toEqual(["alice"]);
    expect(default_recipients("alice", [], now - DESTINATION_MEMORY_MS - 1, now)).toEqual([
      "alice",
    ]);
  });

  it("remembers a fresh destination when everyone is showing", () => {
    expect(default_recipients("", ["alice", "bob"], now - 1000, now)).toEqual(["alice", "bob"]);
    expect(default_recipients("", ["alice"], now - DESTINATION_MEMORY_MS, now)).toEqual(["alice"]);
  });

  it("forgets a destination older than five minutes", () => {
    expect(
      default_recipients("", ["alice"], now - DESTINATION_MEMORY_MS - 1, now),
    ).toEqual([]);
    expect(default_recipients("", ["alice"], 0, now)).toEqual([]);
  });

  it("does not trust a destination from the future", () => {
    expect(default_recipients("", ["alice"], now + 1000, now)).toEqual([]);
  });

  it("returns a copy the caller may modify", () => {
    const remembered = ["alice"];
    const result = default_recipients("", remembered, now, now);
    result.push("bob");
    expect(remembered).toEqual(["alice"]);
  });
});
