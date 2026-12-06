/*
 * Imported by the generated service worker. A notification shown through the worker is the only
 * kind some browsers (Chrome on Android in particular) allow; choosing one brings the chat back
 * to the foreground instead of opening a duplicate tab.
 */

/*
 * Web Push arrives even when the page is suspended or closed, which is the only way Android can
 * notify while the app is not in front. The payload has already been encrypted to this browser
 * by the service; the push service only carried it. Every push shows a notification — that is
 * what `userVisibleOnly` promises the browser.
 */
self.addEventListener("push", (event) => {
  let data = {};
  try {
    data = event.data ? event.data.json() : {};
  } catch {
    // A payload that is not JSON still has to produce a notification.
  }
  const title =
    typeof data.title === "string" && data.title !== ""
      ? data.title
      : "New chat message";
  event.waitUntil(
    self.registration.showNotification(title, {
      body:
        typeof data.body === "string"
          ? data.body
          : "You have a new chat message.",
      tag: typeof data.tag === "string" ? data.tag : "chat",
      icon: "/chat/pwa-icon-192.png",
      data: { url: typeof data.url === "string" ? data.url : "/chat/" },
    }),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({
        type: "window",
        includeUncontrolled: true,
      });
      for (const client of windows) {
        const url = new URL(client.url);
        if (url.pathname.startsWith("/chat/")) {
          await client.focus();
          return;
        }
      }
      await self.clients.openWindow("/chat/");
    })(),
  );
});
