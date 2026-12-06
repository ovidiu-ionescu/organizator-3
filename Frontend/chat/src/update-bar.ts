/**
 * The chat worker takes over by itself (skipWaiting and clientsClaim), but a page that is
 * already open keeps the module it loaded. That silent gap is how the reaction palette could
 * look broken after a release: the page was still the previous bundle, while the worker and the
 * cache had moved on.
 *
 * When the controller changes after the page already had one, offer a reload. The first
 * installation of the worker is not an update and does not show the bar.
 */
import { button, el } from "./dom";

/// A tab can stay open for days; the browser only checks for a new worker on navigation.
const UPDATE_CHECK_MS = 60 * 60 * 1000;

let shown = false;

function show_update_bar(): void {
  if (shown) return;
  shown = true;

  const bar = el("div", "chat-update-bar");
  bar.setAttribute("role", "status");
  const reload = button("Reload", "button primary");
  const dismiss = button("Dismiss", "button");
  dismiss.addEventListener("click", () => {
    bar.remove();
    // A later update should be able to say so again.
    shown = false;
  });
  reload.addEventListener("click", () => window.location.reload());
  bar.append(
    el("span", "chat-update-text", "A newer version of the chat is ready."),
    reload,
    dismiss,
  );
  document.body.append(bar);
}

export function watch_for_chat_updates(): void {
  if (!("serviceWorker" in navigator)) return;
  let controlled = navigator.serviceWorker.controller !== null;
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (!controlled) {
      // The page was not running a worker; this is the first one claiming it, not an update.
      controlled = true;
      return;
    }
    show_update_bar();
  });

  void navigator.serviceWorker.ready.then((registration) => {
    const check = (): void => {
      registration.update().catch(() => {
        // Offline is the ordinary failure and has nothing to say.
      });
    };
    // A phone may open the app only briefly. Checking on load as well as hourly is what lets a
    // worker that predates the push handler be replaced before it receives the next push.
    check();
    window.setInterval(check, UPDATE_CHECK_MS);
  });
}
