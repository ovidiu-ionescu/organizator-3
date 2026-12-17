/**
 * The image files a clipboard carries, for pasting a screenshot or a copied picture into the
 * compose box.
 *
 * Chromium exposes clipboard images both as `items` (where `kind` says what each entry is) and
 * as `files`; Safari and Firefox mostly fill `files`. Items are read first, because they say
 * which entries are files at all, and `files` is the fallback for a clipboard that has items
 * without any images in them. Other files — a PDF copied from a file manager, say — are left
 * alone: a paste is how a picture gets attached, not a way to attach whatever came with it.
 */

export interface ClipboardImageItem {
  kind: string;
  type: string;
  getAsFile(): File | null;
}

export interface ClipboardImageSource {
  files?: ArrayLike<File> | null;
  items?: ArrayLike<ClipboardImageItem> | null;
}

export function clipboard_images(
  clipboard: ClipboardImageSource | null | undefined,
): File[] {
  if (!clipboard) return [];

  const taken = new Set<string>();
  const from_items = collect(clipboard.items, (item) =>
    item.kind === "file" && item.type.startsWith("image/")
      ? item.getAsFile()
      : null,
  taken);
  if (from_items.length > 0) return from_items;

  return collect(clipboard.files, (file) =>
    file.type.startsWith("image/") ? file : null, taken);
}

function collect<T>(
  entries: ArrayLike<T> | null | undefined,
  image_of: (entry: T) => File | null,
  taken: Set<string>,
): File[] {
  if (!entries) return [];
  const images: File[] = [];
  for (const entry of Array.from(entries)) {
    const file = image_of(entry);
    if (file !== null) images.push(named(file, taken));
  }
  return images;
}

/**
 * A clipboard image is often nameless — Chrome calls a copied picture `image.png`, some
 * browsers and the Android clipboard leave the name empty. The upload and the attachment row
 * need a name, so one is made from the type instead.
 */
function named(file: File, taken: Set<string>): File {
  let name = file.name;
  if (name === "") {
    const extension = extension_for(file.type);
    name = extension === "" ? "pasted-image" : `pasted-image.${extension}`;
    let counter = 2;
    while (taken.has(name)) {
      name =
        extension === "" ? `pasted-image-${counter}` : `pasted-image-${counter}.${extension}`;
      counter += 1;
    }
  }
  taken.add(name);
  if (name === file.name) return file;
  return new File([file], name, { type: file.type, lastModified: file.lastModified });
}

function extension_for(mime: string): string {
  const subtype = mime
    .split("/")[1]
    ?.split(";")[0]
    ?.trim()
    .toLowerCase();
  if (!subtype) return "";
  if (subtype === "jpeg") return "jpg";
  if (subtype === "svg+xml") return "svg";
  if (subtype.endsWith("+xml")) return subtype.slice(0, -4);
  return /^[a-z0-9]+$/.test(subtype) ? subtype : "";
}
