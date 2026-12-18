/*
 * The POST body of something shared into the app.
 *
 * An .ics file, and the system's POST body in general, never reach the page: the worker takes
 * the request the share target points here, keeps what it can read in a Cache, and redirects
 * to the calendar, which reads it and opens its insert form. The other two parts are the
 * share_target in org-manifest.json and shared_event.ts.
 *
 * Images shared with the app come through the same target: the manifest accepts image/* too,
 * because the Organizator app on the home screen is this one, and a shared picture belongs in
 * the chat. The worker stores the images in the chat's share cache — the cache name, key shape
 * and headers are the ones chat/public/share-target.js writes and chat/src/share-target.ts
 * reads — and redirects to /chat/?share=<id>, where the chat attaches them to the compose box.
 *
 * This file is imported by the generated worker (workbox.importScripts in vite.config.ts), so it
 * is served at /share-target.js and deployed through deb-links.
 */
const SHARE_CACHE = "organizator-share";
const SHARE_INBOX = "/share-target/inbox";
const SHARE_PAGE = "/calendar";
const CHAT_SHARE_CACHE = "chat-share";
const CHAT_SHARE_PREFIX = "/chat/__share/";
const CHAT_SHARE_PAGE = "/chat/";
/// The chat reader keeps at most this many images; storing more would be invisible.
const MAX_SHARED_IMAGES = 32;

self.addEventListener("fetch", event => {
  const url = new URL(event.request.url);
  if (
    event.request.method !== "POST" ||
    url.origin !== self.location.origin ||
    url.pathname !== SHARE_PAGE
  ) {
    return;
  }
  // Synchronously, as a fetch listener must: the work is done in the promise it is given.
  event.respondWith(take_share(event.request));
});

const take_share = async request => {
  let chat_id = null;
  try {
    const form = await request.formData();
    const field = name => {
      const value = form.get(name);
      return typeof value === "string" && value !== "" ? value : null;
    };

    // Every file part, whatever the manifest called its field: "ics" and "images" in the
    // manifest, "files" in a variant that declared a single field. The manifest has one
    // share_target and therefore one action, so which file is for which app is decided here,
    // by what the file is: a calendar file goes to the calendar, a picture to the chat.
    const shared = [];
    for (const value of form.values()) {
      if (typeof value !== "string") shared.push(value);
    }

    const images = shared.filter(is_image);
    if (images.length > 0) {
      chat_id = crypto.randomUUID();
      await store_chat_images(chat_id, images);
    } else {
      // Only text/calendar is read as a calendar; a plain string field of the same name is not
      // a file.
      let ics = null;
      for (const value of shared) {
        const name = (value.name || "").toLowerCase();
        const type = (value.type || "").toLowerCase();
        if (type === "text/calendar" || type === "application/ics" || name.endsWith(".ics")) {
          ics = await value.text();
          break;
        }
      }

      const cache = await caches.open(SHARE_CACHE);
      await cache.put(
        SHARE_INBOX,
        new Response(
          JSON.stringify({
            title: field("title"),
            text: field("text"),
            url: field("url"),
            ics,
          }),
          { headers: { "Content-Type": "application/json" } }
        )
      );
    }
  } catch (e) {
    // A body that cannot be read still lands somewhere useful: the chat for images, the
    // calendar otherwise. There is nothing to retry: the system will not send the share again.
  }
  const page =
    chat_id !== null
      ? `${CHAT_SHARE_PAGE}?share=${encodeURIComponent(chat_id)}`
      : `${SHARE_PAGE}?share-target=1`;
  return Response.redirect(new URL(page, self.location.origin), 303);
};

const is_image = file => {
  const type = (file.type || "").toLowerCase();
  if (type.startsWith("image/")) return true;
  // Some sharing apps label a picture as application/octet-stream; the extension still says
  // what it is.
  return /\.(png|jpe?g|gif|webp|avif|heic|heif|bmp)$/i.test(file.name || "");
};

const store_chat_images = async (id, images) => {
  const cache = await caches.open(CHAT_SHARE_CACHE);
  const base = `${CHAT_SHARE_PREFIX}${id}`;
  // Whatever an earlier share left behind and nobody opened is gone: a share is the reader's
  // latest intent, and an unclaimed picture should not sit in the cache forever.
  const previous = await cache.keys();
  await Promise.all(
    previous
      .filter(key => new URL(key.url).pathname.startsWith(CHAT_SHARE_PREFIX))
      .map(key => cache.delete(key))
  );

  const list = images.slice(0, MAX_SHARED_IMAGES);
  for (let index = 0; index < list.length; index += 1) {
    const file = list[index];
    await cache.put(
      `${base}/${index}`,
      new Response(file, {
        headers: {
          "Content-Type": file.type || "application/octet-stream",
          "X-File-Name": encodeURIComponent(shared_name(file, index)),
        },
      })
    );
  }
  await cache.put(
    `${base}/meta`,
    new Response(JSON.stringify({count: list.length}), {
      headers: {"Content-Type": "application/json"},
    })
  );
};

/// A clipboard/share file is sometimes nameless; the chat reader and the upload need one.
const shared_name = (file, index) => {
  if (file.name) return file.name;
  const subtype = (file.type.split("/")[1] || "").split(";")[0].toLowerCase();
  const extension =
    subtype === "jpeg" ? "jpg" : /^[a-z0-9]+$/.test(subtype) ? subtype : "img";
  return `shared-image-${index + 1}.${extension}`;
};
