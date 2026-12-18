/*
 * Images shared into the chat from the phone's share sheet.
 *
 * The manifest names POST /chat/share as its share target. A share arrives there as a
 * multipart form, which a page cannot read, so the worker takes it: it keeps the images in a
 * Cache the page can open and redirects to /chat/?share=<id>, where src/share-target.ts reads
 * them into the compose box. The cache name and the key prefix have to agree with that file.
 *
 * Imported by the generated worker (workbox.importScripts in vite.config.ts), so it is served
 * at /chat/share-target.js and deployed beside sw.js.
 */
const SHARE_CACHE = "chat-share";
const SHARE_PREFIX = "/chat/__share/";
const SHARE_PATH = "/chat/share";
const SHARE_PAGE = "/chat/";

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (
    event.request.method !== "POST" ||
    url.origin !== self.location.origin ||
    url.pathname !== SHARE_PATH
  ) {
    return;
  }
  event.respondWith(take_share(event.request));
});

const take_share = async (request) => {
  const id = crypto.randomUUID();
  try {
    const form = await request.formData();
    const files = [];
    for (const value of form.getAll("images")) {
      if (typeof value === "string") continue;
      const type = (value.type || "").toLowerCase();
      if (!type.startsWith("image/")) continue;
      files.push(value);
    }

    const cache = await caches.open(SHARE_CACHE);
    const base = `${SHARE_PREFIX}${id}`;
    // Whatever an earlier share left behind and nobody opened is gone: a share is the reader's
    // latest intent, and an unclaimed picture should not sit in the cache forever.
    const previous = await cache.keys();
    await Promise.all(
      previous
        .filter((key) => new URL(key.url).pathname.startsWith(SHARE_PREFIX))
        .map((key) => cache.delete(key)),
    );

    for (let index = 0; index < files.length; index += 1) {
      const file = files[index];
      await cache.put(
        `${base}/${index}`,
        new Response(file, {
          headers: {
            "Content-Type": file.type || "application/octet-stream",
            "X-File-Name": encodeURIComponent(shared_name(file, index)),
          },
        }),
      );
    }
    await cache.put(
      `${base}/meta`,
      new Response(JSON.stringify({ count: files.length }), {
        headers: { "Content-Type": "application/json" },
      }),
    );
  } catch (e) {
    // An unreadable body still lands in the chat, with nothing attached; the system will not
    // send the share again.
  }
  return Response.redirect(
    new URL(`${SHARE_PAGE}?share=${encodeURIComponent(id)}`, self.location.origin),
    303,
  );
};

function shared_name(file, index) {
  if (file.name) return file.name;
  const subtype = (file.type.split("/")[1] || "").split(";")[0].toLowerCase();
  const extension =
    subtype === "jpeg" ? "jpg" : /^[a-z0-9]+$/.test(subtype) ? subtype : "img";
  return `shared-image-${index + 1}.${extension}`;
}
