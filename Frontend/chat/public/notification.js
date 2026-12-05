/*
 * Imported by the generated service worker. A notification shown through the worker is the only
 * kind some browsers (Chrome on Android in particular) allow; choosing one brings the chat back
 * to the foreground instead of opening a duplicate tab.
 */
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
