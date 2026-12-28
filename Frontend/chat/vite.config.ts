import { defineConfig } from "vite";
import { VitePWA } from "vite-plugin-pwa";

/// Served under /chat/. The chat API and its socket are same-origin, so the identity cookie rides
/// every request: nginx strips /chat before the service sees /api/... or /ws. The development
/// server has to do the same rewriting, or the browser would be talking to URLs production does
/// not have.
const identity = "http://localhost:8080";
const chat_api = "http://127.0.0.1:8084";

export default defineConfig({
  base: "/chat/",
  server: {
    open: "/chat/",
    proxy: {
      // The session is the identity service's: sign-in, sign-out and /me.
      "/organizator/login": {
        target: identity,
        changeOrigin: true,
        secure: false,
        rewrite: (path) => path.replace(/^\/organizator/, ""),
      },
      "/organizator/logout": {
        target: identity,
        changeOrigin: true,
        secure: false,
        rewrite: (path) => path.replace(/^\/organizator/, ""),
      },
      "/organizator/me": {
        target: identity,
        changeOrigin: true,
        secure: false,
        rewrite: (path) => path.replace(/^\/organizator/, ""),
      },
      "/chat/api/": {
        target: chat_api,
        changeOrigin: true,
        secure: false,
        rewrite: (path) => path.replace(/^\/chat\/api/, ""),
      },
      "/chat/ws": {
        target: "ws://127.0.0.1:8084",
        ws: true,
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/chat/, ""),
      },
    },
  },
  plugins: [
    VitePWA({
      // Chat data is on the server; a reload after an update loses nothing, so the new worker
      // may take over without asking.
      registerType: "autoUpdate",
      // main.ts registers the worker itself, with updateViaCache: "none". The generated
      // registerSW.js cannot pass that option, and imported scripts (notification.js) would
      // otherwise be allowed to come from the HTTP cache and install an old push handler.
      injectRegister: null,
      // A worker registered against the dev server would outlive the session and serve stale
      // assets from it.
      devOptions: { enabled: false },
      manifest: {
        name: "Organizator Chat",
        short_name: "Chat",
        description: "Messages between Organizator users",
        id: "/chat/",
        start_url: "/chat/",
        scope: "/chat/",
        display: "standalone",
        background_color: "#0b121b",
        theme_color: "#101722",
        icons: [
          {
            src: "pwa-icon-192.png",
            sizes: "192x192",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "pwa-icon-512.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "any",
          },
          {
            src: "pwa-icon-512.png",
            sizes: "512x512",
            type: "image/png",
            purpose: "maskable",
          },
        ],
        // Images shared from another app's share sheet on the phone. The POST lands on the
        // worker's own listener (public/share-target.js), which stores the images and redirects
        // to /chat/?share=<id>; src/share-target.ts hands them to the compose box.
        share_target: {
          action: "/chat/share",
          method: "POST",
          enctype: "multipart/form-data",
          params: {
            files: [
              {
                name: "images",
                accept: ["image/*"],
              },
            ],
          },
        },
      },
      workbox: {
        // The shell, its bundle and the markdown renderer: what a page needs offline.
        globPatterns: ["**/*.{js,wasm,css,html,svg,png}"],
        // The shared wasm module now includes the Graphviz port used by the memo link graph and
        // exceeds workbox's 2 MiB default; it still belongs in the precache.
        maximumFileSizeToCacheInBytes: 8 * 1024 * 1024,
        navigateFallback: "/chat/index.html",
        // The API, the media and the socket are never the shell. A cached message list or a
        // cached 401 is worse than being told the server cannot be reached.
        navigateFallbackDenylist: [/^\/chat\/api\//, /^\/chat\/ws$/],
        ignoreURLParametersMatching: [/.*/],
        cleanupOutdatedCaches: true,
        clientsClaim: true,
        skipWaiting: true,
        // One file to deploy beside the app, like the memo worker.
        inlineWorkboxRuntime: true,
        // Focuses an open chat when a notification is chosen (public/notification.js), and
        // receives images shared into the chat from the phone's share sheet
        // (public/share-target.js).
        importScripts: ["notification.js", "share-target.js"],
        runtimeCaching: [
          {
            // The menu's pictures are outside /chat/ but part of what the page shows. They are
            // public and small, unlike attachments, which are deliberately not cached.
            urlPattern: ({ url }: { url: URL }) =>
              url.pathname.startsWith("/images/"),
            handler: "StaleWhileRevalidate",
            method: "GET",
            options: {
              cacheName: "chat-images",
              expiration: {
                maxEntries: 40,
                maxAgeSeconds: 30 * 24 * 60 * 60,
                purgeOnQuotaError: true,
              },
              cacheableResponse: { statuses: [200] },
            },
          },
        ],
      },
    }),
  ],
  build: {
    target: "es2022",
  },
});
