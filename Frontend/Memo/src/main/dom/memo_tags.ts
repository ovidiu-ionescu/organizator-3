import { fold } from "./util.js";

/// A tag is # followed by letters, digits, underscores or hyphens. It has to start at the
/// beginning of the text or after a character that is not part of a word or another hash, so
/// `foo#bar` and `##bar` are not tags.
const TAG_IN_TEXT = String.raw`(?:^|[^\p{L}\p{N}_#])#([\p{L}\p{N}_-]+)`;
const TAG_TOKEN = /^[\p{L}\p{N}_-]+$/u;

export interface ParsedSearch {
  /// The ordinary words to search for, without the tag tokens.
  text: string;
  /// The tags every hit must have, folded the same way as text for the local comparison.
  tags: string[];
}

/// All tags in a memo text, lower-cased and without accents so they compare like the server's
/// `unaccent(lower(...))`.
export function extract_tags(text: string): string[] {
  const found = new Set<string>();
  for (const match of fold(text).matchAll(new RegExp(TAG_IN_TEXT, "gu"))) {
    const tag = match[1];
    if (tag !== undefined) found.add(tag);
  }
  return [...found];
}

/// Split a search expression into its `#tag` filters and the remaining words.
export function parse_search(criteria: string): ParsedSearch {
  const words: string[] = [];
  const tags: string[] = [];
  for (const token of criteria.trim().split(/\s+/u)) {
    if (token.length > 1 && token.startsWith("#")) {
      const body = token.slice(1);
      if (TAG_TOKEN.test(body)) {
        const tag = fold(body);
        if (!tags.includes(tag)) tags.push(tag);
        continue;
      }
    }
    if (token !== "") words.push(token);
  }
  return { text: words.join(" "), tags };
}

/// Whether the memo text carries every one of the requested tags.
export function has_all_tags(text: string, tags: string[]): boolean {
  if (tags.length === 0) return true;
  const found = new Set(extract_tags(text));
  return tags.every((tag) => found.has(fold(tag)));
}
