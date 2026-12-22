# Organizator Chat

Messages between the users who hold the `chat` role. The service is Rust/Axum (like the
videocall signaling service) and the page is vanilla TypeScript with web components; markdown is
rendered by the existing `organizator-wasm` module, the same one the memo editor uses.

The page lives at `/chat/`, its API at `/chat/api/`, and its WebSocket at `/chat/ws`.

## How access is decided

PostgreSQL row-level security does it, not the service:

- a message is readable by its sender and by the users in `message_recipients`;
- only the sender may edit it or mark it deleted; a recipient may update only their own
  `read_at`;
- reactions and attachments are readable only while the message is readable and not deleted;
- a user cannot add themselves as a recipient of somebody else's message: a trigger checks that
  the message really belongs to the sender named in the recipient row;
- notification preferences, favourites and push subscriptions are readable only by their owner.

The service connects as `organizator_prod`, the table owner, so every chat table is `FORCE ROW
LEVEL SECURITY`. The rules live in `Backend/Server/SQL/Updates/011_chat.sql` and
`012_chat_favourites.sql`; the test that holds them still is
`Backend/Server/SQL/tests/verify_chat_rls.sql`.

The `chat` role is created by that update. Assign it in the user administration screen; the user
must sign in again before the token carries it.

## Data

| table | what it holds |
|---|---|
| `messages` | sender, markdown body, `reply_to_id` for threading, timestamps, soft-delete flag |
| `message_recipients` | one row per recipient, with `read_at`; also carries `sender_id` so the policies do not recurse into `messages` |
| `message_reactions` | `(message_id, user_id, emoji)`, unique per person and emoji |
| `chat_multimedia` | original filename, mime type, size, extension; the file on disk is `<uuid v7>.<extension>` |
| `chat_notification_prefs` | method (`none`/`web`/`email`), frequency (`instant`/`off`), email address |
| `chat_favourites` | `(user_id, favourite_id)`: the contacts one reader keeps in the shorter list; private to that reader |
| `chat_push_subscriptions` | one endpoint and its `p256dh`/`auth` keys per browser the reader subscribed; private to that reader |
| `chat_push_config` | the VAPID private key, generated on the first start and kept so subscriptions survive restarts |

Attachments live under `file_storage.path` from the settings, or under `$STATE_DIRECTORY` when
systemd provides it (the unit's `StateDirectory=chat-files`). The service writes them; nginx never
serves that directory. `GET /chat/api/media/{uuid}` checks the cookie and lets RLS decide whether
the row — and therefore the file — exists for the caller.

## API

All endpoints require the session cookie and the `chat` role. Errors are JSON
`{"error": "..."}` (the shared database handler turns SQLSTATE refusals into 403/400/404).

| method & path | body / query | answers |
|---|---|---|
| `GET /chat/api/messages` | `q`, `sender`, `recipient`, `with`, `from`, `to` (ISO), `beforeId` | `{messages:[...]}`, newest first, at most `history_limit` |
| `POST /chat/api/messages` | `{body, recipients:[username], replyToId}` | `201` message |
| `GET /chat/api/messages/{id}` | — | one message the caller may read; `404` otherwise. A reply quote uses it when the original is older than the loaded page |
| `PUT /chat/api/messages/{id}` | `{body}` | sender only; the edited message |
| `DELETE /chat/api/messages/{id}` | — | sender only; soft delete, body cleared |
| `POST /chat/api/messages/read` | `{ids:[...]}` | `{updated:n}`; sets the reader's receipts |
| `POST /chat/api/messages/{id}/reactions` | `{emoji}` | the message |
| `DELETE /chat/api/messages/{id}/reactions/{emoji}` | — | the message |
| `POST /chat/api/messages/{id}/attachments` | multipart field `file` | `201` the message; one file per request |
| `GET /chat/api/media/{uuid}` | — | the file, inline for images, attachment otherwise |
| `GET /chat/api/contacts` | — | `{contacts:[{id,name,favourite}]}` — users with the chat role, excluding the caller |
| `PUT /chat/api/contacts/{name}/favourite` | `{favourite: true\|false}` | `204`; idempotent. The target must be a chat contact |
| `GET /chat/api/push/key` | — | `{publicKey}` — the VAPID key a browser subscribes with |
| `PUT /chat/api/push/subscription` | `{endpoint, keys:{p256dh, auth}}` | `204`; the browser's subscription |
| `DELETE /chat/api/push/subscription` | `{endpoint}` | `204`; removes the reader's own subscription |
| `GET/PUT /chat/api/preferences` | `{method, frequency, email}` | the saved preference, including `mutedUntil` (epoch ms or `null`); saving settings preserves an active mute |
| `PUT /chat/api/mute` | `{minutes}` | mutes notifications until that many minutes from now, or adds them to the current mute’s end; answers the saved preference |
| `DELETE /chat/api/mute` | — | clears the mute; answers the saved preference |

A recipient's copy of a message names only their own receipt, and only a replied-to message they
may read; the sender's copy names every recipient and its read times. The real-time copies are
built the same way, so a push never shows more than a direct read would.

## Contacts and favourites

`GET /contacts` marks each contact with `favourite`, and the star beside a name toggles it with
`PUT /contacts/{name}/favourite`. Every user list has two versions, Favourites and All, and the
page shows Favourites by default when at least one contact is starred — the sidebar, the
sender/recipient filter selects and the compose recipient picker. A favourite is private: the
starred person is not told and cannot see the row.

## WebSocket

`/chat/ws` carries server-to-browser events only. Writes go through the REST API so a failure has
a status the page can show. Frames:

```json
{"type":"ready","user":{"name":"alice"}}
{"type":"message","message":{...}}
{"type":"notification","message":{...}}
{"type":"pong"}
```

A `message` event is sent to every participant after a create, edit, delete, reaction or read
receipt. A `notification` accompanies a new message for its recipients; the page shows it only
when it has no push subscription of its own. The client sends `{"type":"ping"}` when it wants to
check the connection and `{"type":"presence","visible":true|false}` on connect and whenever the
page becomes visible or hidden; the server also sends WebSocket pings every 25 seconds. Presence
is what lets the service skip a push while the reader is looking at the message.

## Notifications

- **Web Push** — with the `web` method and `instant` frequency, the page subscribes the browser
  with the service's VAPID key and registers the subscription. On a new message the service
  pushes to every subscription of the recipients, except a reader whose chat page says it is
  visible (they are already looking at the message). The service worker's `push` handler shows
  the notification, so it arrives while the PWA is backgrounded or closed, which is the normal
  case on Android. The push payload is encrypted end to end to the browser by Web Push; the push
  service (FCM on Android) carries ciphertext. The sender and text still appear on the lock
  screen, as they do for the page's own notification.
- **Page fallback** — without a push subscription (no permission, an unsupported browser, or the
  new tables not applied), the page shows the `notification` WebSocket event itself while it is
  alive and the tab is hidden. A subscription being active turns the page's copy off, so the two
  deliveries cannot double up.
- **Permission** — requested from the settings dialog, because browsers only grant it from a
  user gesture. Android Chrome answers "denied" without a prompt after a refusal; the dialog
  says so, and only the browser's site settings can undo it.
- **Email** — when `[email] enabled` is true, an instant email is sent to each recipient whose
  preference is `email`. The email carries no sender or message text. The client in
  `chat-server/src/email.rs` speaks plain SMTP to a relay on the same host (no TLS, no AUTH); do
  not point it at a remote server.
- **Frequency** — `instant` or `off`. A daily digest is not implemented; the schema does not
  pretend otherwise.
- **Mute** — the bell button in the header opens a mute dialog. A mute defaults to one hour;
  choosing another duration, or pressing *Extend mute* while already muted, adds that time to
  the current mute’s end. *Unmute* clears it immediately. The deadline is stored in
  `chat_notification_prefs.muted_until`; `chat_push_targets` and `chat_email_targets` omit a
  muted reader, and the open page’s fallback notification checks the deadline too. An expired
  mute stops suppressing notifications without needing cleanup.

## Installable app and service worker

`npm run build` emits `sw.js`, `registerSW.js`, `manifest.webmanifest` and the icons. The worker is
registered at `/chat/sw.js`, so its scope is `/chat/`. The memo worker keeps its `/` scope and its
`/chat` navigation denylist; the narrower chat worker takes the chat over once it is installed.

- The install precaches the shell, its bundle, the wasm renderer and the icons, so a hard load
  with the server unreachable is answered from `/chat/index.html`.
- `/chat/api/` and `/chat/ws` are excluded from the navigation fallback, and API and media
  responses are never cached: messages and attachments stay the server's.
- `/images/` is cached stale-while-revalidate for the menu icons.
- Updates are applied automatically (`registerType: autoUpdate`); a reload loses no chat state.
- `public/notification.js` is imported by the worker. It holds the `push` handler that shows a
  notification while the page is closed, and it focuses an open chat (or opens `/chat/`) when a
  notification is chosen. The page uses `registration.showNotification` where `new Notification`
  is not allowed — Chrome on Android in particular.
- The large icon is `notification-chat-icon.png`, the chat app's own PWA icon (`pwa-icon-192.png`) in
  colour. Android needs it: with only the status-bar badge set, the badge is not drawn. The
  small status-bar icon is `notification-tulip-badge.png`, the tulip from the memo app's
  `tulip-blue.svg` as a white silhouette on transparency, tinted by the platform. Their SVG
  sources sit beside the PNGs in `public/`; the PNGs are rendered with ImageMagick:
  ```bash
  magick -background none notification-chat-icon.svg -resize 192x192 PNG32:notification-chat-icon.png
  magick -background none notification-tulip-badge.svg -resize 96x96 PNG32:notification-tulip-badge.png
  ```
  The file names carry what the image is because browsers cache notification images by URL:
  changing the art under an old name can keep the previous image, or a failed fetch, in place.
  Settings → **Send a test notification** shows both images without waiting for a message.
- Sharing an image from another app on the phone uses the manifest's `share_target`
  (`POST /chat/share`, `multipart/form-data`, images only). The page cannot read a POST body, so
  `public/share-target.js`, imported by the worker, reads the form, stores the images in the
  `chat-share` Cache and redirects to `/chat/?share=<id>`; `src/share-target.ts` reads and clears
  them and attaches them to the compose box. Share target entries appear only in an installed
  PWA (Android Chrome); the manifest may take a while to refresh in an existing installation, or
  removing and reinstalling the app picks it up at once.

nginx must serve `/chat/manifest.webmanifest` as `application/manifest+json`; the snippet has the
exact location for it. Without that the app still works, but some browsers will not offer to
install it.

## Running it

1. Apply the schema updates once, oldest first:
   ```bash
   psql -h localhost -U postgres -d organizator_prod -f Backend/Server/SQL/Updates/011_chat.sql
   psql -h localhost -U postgres -d organizator_prod -f Backend/Server/SQL/Updates/012_chat_favourites.sql
   psql -h localhost -U postgres -d organizator_prod -f Backend/Server/SQL/Updates/013_chat_push.sql
   psql -h localhost -U postgres -d organizator_prod -f Backend/Server/SQL/Updates/016_chat_mute.sql
   ```
2. Build and install. The debian package does all of this:
   ```bash
   cd Backend/Server && cargo build --release -p chat-server
   cd Frontend/chat && npm ci && npm run build
   ```
   The binary goes to `/usr/bin/chat-server`, the settings to
   `/etc/chat-server/settings.toml`, and `dist/` to `/var/www/organizator.ro/chat/`.
3. The unit runs as `DynamicUser` and reads the database password from the `postgres_password`
   credential, the same one the identity and memo services use:
   ```ini
   LoadCredentialEncrypted=postgres_password:/etc/credstore/postgres_password
   ```
   `StateDirectory=chat-files` makes `/var/lib/chat-files` (or `/var/lib/private/chat-files`
   under `DynamicUser`) the writable, persistent attachment directory. The service uses
   `$STATE_DIRECTORY` when systemd sets it and falls back to `[file_storage] path` from the
   settings for a manual run.
4. nginx needs the chat blocks from `Frontend/Nginx/snippets/organizator` (and the WebSocket
   block from `organizator.snippet` on the front server). Without the WebSocket block the page
   still loads and sends, but new messages do not arrive until a reload.
5. Add the `chat` role to the users who should have it. Chat is in the memo, calendar and user
   administration menus before Videocall; the chat page itself carries the same menu with the
   other destinations. The memo and user administration builds have to be deployed for their
   entries to appear.

## Development

```bash
npm install
npm run dev     # http://localhost:5173/chat/
npm test
npm run build
```

The Vite proxy sends `/organizator/login|logout|me` to the identity service on `:8080`,
`/chat/api/` to the chat service on `:8084`, and `/chat/ws` to the same service. The wasm package
is copied from `../organizator-wasm/pkg` by the `predev`/`prebuild` scripts.
