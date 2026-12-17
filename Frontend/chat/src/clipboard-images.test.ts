import { describe, expect, it } from "vitest";

import { clipboard_images } from "./clipboard-images";

const file = (name: string, type: string, bytes = "x"): File =>
  new File([bytes], name, { type });

const item = (file: File | null, kind = "file", type = file?.type ?? "") => ({
  kind,
  type,
  getAsFile: () => file,
});

describe("clipboard_images", () => {
  it("reads images from the clipboard items", () => {
    const photo = file("photo.png", "image/png");
    const result = clipboard_images({
      items: [item(photo), item(null, "string", "text/plain")],
    });
    expect(result).toEqual([photo]);
  });

  it("ignores files that are not images", () => {
    const pdf = file("invoice.pdf", "application/pdf");
    expect(clipboard_images({ items: [item(pdf)] })).toEqual([]);
    expect(clipboard_images({ files: [pdf] })).toEqual([]);
  });

  it("falls back to clipboard files when there are no image items", () => {
    const photo = file("screenshot.png", "image/png");
    expect(clipboard_images({ items: [], files: [photo] })).toEqual([photo]);
    expect(clipboard_images({ files: [photo, file("a.txt", "text/plain")] })).toEqual([
      photo,
    ]);
  });

  it("gives a nameless clipboard image a name from its type", () => {
    const result = clipboard_images({
      items: [item(file("", "image/png"))],
    });
    expect(result.map((image) => image.name)).toEqual(["pasted-image.png"]);
    expect(result[0]?.type).toBe("image/png");
  });

  it("keeps the names the clipboard provided", () => {
    const result = clipboard_images({
      items: [item(file("image.png", "image/png"))],
    });
    expect(result.map((image) => image.name)).toEqual(["image.png"]);
  });

  it("names several nameless images distinctly", () => {
    const result = clipboard_images({
      items: [item(file("", "image/jpeg")), item(file("", "image/jpeg"))],
    });
    expect(result.map((image) => image.name)).toEqual([
      "pasted-image.jpg",
      "pasted-image-2.jpg",
    ]);
  });

  it("handles a missing clipboard or a clipboard with nothing in it", () => {
    expect(clipboard_images(null)).toEqual([]);
    expect(clipboard_images({})).toEqual([]);
    expect(clipboard_images({ items: [item(null, "string", "text/plain")] })).toEqual([]);
  });
});
