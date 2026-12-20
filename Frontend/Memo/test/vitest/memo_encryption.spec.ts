import {beforeAll, describe, expect, it} from "vitest";
import init, {has_encrypted_segments, memo_encrypt} from "@wasm/organizator_wasm";

beforeAll(async () => {
  await init();
});

describe("Detecting encrypted memo text", () => {
  it("recognises base64 encrypted sections", () => {
    expect(
      has_encrypted_segments(
        "# a memo\nAGjlz4sBAAB/IiIgkM4A0CbkAHqAm26s\nmore text Amjlz4sBAAAAwHr7o23ch32Ne8WVlfVH"
      )
    ).to.be.true;
    const encrypted = memo_encrypt("# t\n「The secret」", "secret", 1797800506192);
    expect(has_encrypted_segments(encrypted)).to.be.true;
  });

  it("does not mistake plain text or secret markers for encryption", () => {
    expect(has_encrypted_segments("plain text no secrets")).to.be.false;
    expect(has_encrypted_segments("# memo\n「secret」")).to.be.false;
    expect(has_encrypted_segments("http://www.positioniseverything")).to.be.false;
    expect(has_encrypted_segments("short AAAA")).to.be.false;
  });
});
