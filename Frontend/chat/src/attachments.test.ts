import { describe, expect, it } from "vitest";

import { attachment_summary, first_image, is_previewable_image } from "./attachments";
import type { Attachment } from "./types";

const photo = (id: string): Attachment => ({
  id,
  filename: `${id}.png`,
  mimeType: "image/png",
  sizeBytes: 10,
});

const note: Attachment = {
  id: "note",
  filename: "notes.txt",
  mimeType: "text/plain",
  sizeBytes: 5,
};

describe("is_previewable_image", () => {
  it("accepts the raster types the message list draws", () => {
    expect(is_previewable_image(photo("a"))).toBe(true);
    expect(is_previewable_image(note)).toBe(false);
    expect(
      is_previewable_image({ ...photo("b"), mimeType: "image/svg+xml" }),
    ).toBe(false);
  });
});

describe("first_image", () => {
  it("finds a photo after files that are not images", () => {
    expect(first_image([note, photo("a")])?.id).toBe("a");
  });

  it("is null for no attachments or none that can be drawn", () => {
    expect(first_image(undefined)).toBeNull();
    expect(first_image([])).toBeNull();
    expect(first_image([note])).toBeNull();
  });
});

describe("attachment_summary", () => {
  it("says when an otherwise empty message is a photo", () => {
    expect(attachment_summary([photo("a")])).toBe("a photo");
    expect(attachment_summary([photo("a"), photo("b")])).toBe("2 photos");
  });

  it("names a lone other file and counts several", () => {
    expect(attachment_summary([note])).toBe("a file: notes.txt");
    expect(attachment_summary([note, photo("a")])).toBe("2 files");
  });

  it("is empty when there is nothing attached", () => {
    expect(attachment_summary(undefined)).toBe("");
    expect(attachment_summary([])).toBe("");
  });
});
