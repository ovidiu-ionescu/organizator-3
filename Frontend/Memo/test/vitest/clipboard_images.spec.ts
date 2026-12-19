import {describe, expect, it} from "vitest";
import {clipboard_images} from "@dom/clipboard-images.js";

const file = (name: string, type: string, bytes = "x"): File =>
  new File([bytes], name, {type});

const item = (entry: File | null, kind = "file", type = entry?.type ?? "") => ({
  kind,
  type,
  getAsFile: () => entry,
});

describe("Pasting images into a memo", () => {
  it("should find an image in the clipboard items", () => {
    const photo = file("photo.png", "image/png");
    expect(clipboard_images({items: [item(photo), item(null, "string", "text/plain")]})).to.deep.equal([photo]);
  });

  it("should ignore files that are not images", () => {
    const pdf = file("invoice.pdf", "application/pdf");
    expect(clipboard_images({items: [item(pdf)]})).to.deep.equal([]);
    expect(clipboard_images({files: [pdf]})).to.deep.equal([]);
  });

  it("should fall back to the clipboard files when there are no image items", () => {
    const photo = file("screenshot.png", "image/png");
    expect(clipboard_images({items: [], files: [photo, file("a.txt", "text/plain")]})).to.deep.equal([photo]);
  });

  it("should give a nameless clipboard image a name with an extension", () => {
    const images = clipboard_images({items: [item(file("", "image/jpeg"))]});
    expect(images.map((image) => image.name)).to.deep.equal(["pasted-image.jpg"]);
    expect(images[0]?.type).to.equal("image/jpeg");
  });

  it("should name several nameless images distinctly", () => {
    const images = clipboard_images({
      items: [item(file("", "image/png")), item(file("", "image/png"))],
    });
    expect(images.map((image) => image.name)).to.deep.equal(["pasted-image.png", "pasted-image-2.png"]);
  });

  it("should keep the names the clipboard provided", () => {
    const images = clipboard_images({items: [item(file("image.png", "image/png"))]});
    expect(images.map((image) => image.name)).to.deep.equal(["image.png"]);
  });

  it("should handle a missing or empty clipboard", () => {
    expect(clipboard_images(null)).to.deep.equal([]);
    expect(clipboard_images({})).to.deep.equal([]);
    expect(clipboard_images({items: [item(null, "string", "text/plain")]})).to.deep.equal([]);
  });
});
