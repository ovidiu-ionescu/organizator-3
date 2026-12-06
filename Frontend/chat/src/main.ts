import "./styles.css";

import { start } from "./app";
import { log_error, log_info, log_warn } from "./log";
import { watch_for_chat_updates } from "./update-bar";

log_info("chat frontend loaded", { url: window.location.href });

if ("serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker
      .register("/chat/sw.js", {
        scope: "/chat/",
        // The worker imports notification.js and precaches it. With the default "imports"
        // policy the HTTP cache may answer for that import, installing a worker whose push
        // handler predates the current release. None makes every install read the real files.
        updateViaCache: "none",
      })
      .catch((error) => log_warn("could not register the chat worker", error));
  });
}

watch_for_chat_updates();

const root = document.querySelector<HTMLElement>("#app");
if (root === null) {
  log_error("the page has no #app element to mount the chat into");
  throw new Error("The page has no #app element to mount the chat into.");
}
void start(root);
