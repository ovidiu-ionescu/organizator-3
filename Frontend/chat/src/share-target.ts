/**
 * Images shared into the chat from another app on the phone.
 *
 * The manifest names POST /chat/share as the share target. public/share-target.js — the
 * service worker's own listener — takes the multipart body, writes the images into a Cache and
 * redirects here as /chat/?share=<id>. This module is the other half: it reads the images back,
 * deletes what it stored, and hands them to the compose box. The cache name, the key prefix and
 * the query parameter have to agree with that worker file.
 */
import { log_warn } from "./log";

/** The Cache storage the worker writes a share into. Must agree with public/share-target.js. */
export const SHARE_CACHE_NAME = "chat-share";
const SHARE_PREFIX = "/chat/__share/";
const SHARE_PARAM = "share";
/** A share of many pictures at once is still a message; the cap only bounds a hand-made entry. */
const MAX_SHARED_FILES = 32;

/** The subset of the Cache API this module uses, so a unit test can stand in for it. */
export interface SharedCache {
  match(key: RequestInfo | URL): Promise<Response | undefined>;
  delete(key: RequestInfo | URL): Promise<boolean>;
  keys(): Promise<readonly Request[]>;
}

/** The share id in the page's address, if this page is where a share landed. */
export function shared_id_from_url(search: string): string | null {
  const id = new URLSearchParams(search).get(SHARE_PARAM);
  if (id === null || id === "") return null;
  // The worker puts a UUID there. Anything else is not one of its addresses, and must not be
  // allowed to name a key outside the share prefix.
  return /^[A-Za-z0-9-]{1,64}$/.test(id) ? id : null;
}

/** Read and delete the images the worker stored for this share. */
export async function take_shared_files(id: string): Promise<File[]> {
  if (typeof caches === "undefined") return [];
  try {
    const cache = await caches.open(SHARE_CACHE_NAME);
    return await read_shared_files(cache, id);
  } catch (error) {
    log_warn("could not open the shared-file cache", error);
    return [];
  }
}

export async function read_shared_files(
  cache: SharedCache,
  id: string,
): Promise<File[]> {
  const base = `${SHARE_PREFIX}${id}`;
  const files: File[] = [];
  try {
    const meta_response = await cache.match(`${base}/meta`);
    if (meta_response === undefined) return [];
    const meta: unknown = await meta_response.json();
    if (
      typeof meta !== "object" ||
      meta === null ||
      !("count" in meta) ||
      typeof meta.count !== "number" ||
      !Number.isFinite(meta.count)
    ) {
      return [];
    }
    const count = Math.max(0, Math.min(Math.floor(meta.count), MAX_SHARED_FILES));
    for (let index = 0; index < count; index += 1) {
      const response = await cache.match(`${base}/${index}`);
      if (response === undefined) continue;
      const blob = await response.blob();
      const type = response.headers.get("Content-Type") ?? blob.type;
      const name = decode_name(response.headers.get("X-File-Name"), index);
      files.push(new File([blob], name, { type }));
    }
    return files;
  } catch (error) {
    log_warn("could not read the shared files", error);
    return [];
  } finally {
    await delete_share(cache, base);
  }
}

async function delete_share(cache: SharedCache, base: string): Promise<void> {
  try {
    const keys = await cache.keys();
    const prefix = `${base}/`;
    await Promise.allSettled(
      keys
        .map((request) => new URL(request.url).pathname)
        .filter((path) => path.startsWith(prefix))
        .map((path) => cache.delete(path)),
    );
  } catch (error) {
    log_warn("could not clear the shared files", error);
  }
}

function decode_name(header: string | null, index: number): string {
  if (header === null || header === "") return `shared-image-${index + 1}`;
  try {
    return decodeURIComponent(header);
  } catch {
    return header;
  }
}
