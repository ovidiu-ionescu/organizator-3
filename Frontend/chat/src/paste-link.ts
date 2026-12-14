/**
 * The markdown a pasted URL becomes, or null when the paste is not one http(s) URL.
 *
 * This is the memo editor's rule: a clipboard holding only a URL is written as a link whose
 * label is the host, so a long address does not fill the message. Anything else — text with a
 * URL inside it, a relative path, an unparseable value — is left to the browser's paste.
 */
export function markdown_link_for_paste(text: string): string | null {
  const value = text.trim();
  if (!value.startsWith("http://") && !value.startsWith("https://")) return null;
  try {
    const url = new URL(value);
    return `[${url.hostname}](${value})`;
  } catch {
    return null;
  }
}
