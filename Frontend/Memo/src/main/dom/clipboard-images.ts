/**
 * The image files a clipboard carries, for pasting a screenshot or a copied picture into a
 * memo.
 *
 * Chromium exposes clipboard images through `items` (where `kind` says what each entry is) and
 * also through `files`; Firefox and Safari mostly fill `files`. Items are read first, and
 * `files` is the fallback. Other files — a PDF copied from a file manager, say — are left to
 * the browser's text paste: a picture pasted into a memo is attached, not whatever came with it.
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
  clipboard: ClipboardImageSource | null | undefined
): File[] {
  if (!clipboard) return [];

  const taken = new Set<string>();
  const from_items = collect(
    clipboard.items,
    item =>
      item.kind === "file" && item.type.startsWith("image/") ? item.getAsFile() : null,
    taken
  );
  if (from_items.length > 0) return from_items;

  return collect(
    clipboard.files,
    file => (file.type.startsWith("image/") ? file : null),
    taken
  );
}

function collect<T>(
  entries: ArrayLike<T> | null | undefined,
  image_of: (entry: T) => File | null,
  taken: Set<string>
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
 * A clipboard picture is often nameless. The upload and the markdown link need a name with an
 * extension — the saved name keeps it, and the file route insists on it — so one is made from
 * the type when the clipboard did not give one.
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
