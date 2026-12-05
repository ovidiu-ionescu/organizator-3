import type { Attachment } from "./types";

/** The image types the message list draws inline; the server serves these inline too. */
const PREVIEWABLE_IMAGE_TYPES = new Set([
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
]);

export function is_previewable_image(attachment: Attachment): boolean {
  return PREVIEWABLE_IMAGE_TYPES.has(attachment.mimeType);
}

/** The first image worth showing as a thumbnail, or null when there is none. */
export function first_image(
  attachments: readonly Attachment[] | undefined,
): Attachment | null {
  return attachments?.find(is_previewable_image) ?? null;
}

/**
 * What a message's files are, in the words a quote uses when there is no body to quote:
 * "a photo", "2 photos", "a file: notes.txt", "3 files". An empty string means no files.
 */
export function attachment_summary(
  attachments: readonly Attachment[] | undefined,
): string {
  const files = attachments ?? [];
  if (files.length === 0) return "";

  const images = files.filter(is_previewable_image);
  if (images.length === files.length) {
    return files.length === 1 ? "a photo" : `${files.length} photos`;
  }
  if (files.length === 1) {
    return `a file: ${files[0]?.filename ?? "attachment"}`;
  }
  return `${files.length} files`;
}
