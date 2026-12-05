import "./styles.css";

import { start } from "./app";
import { log_error, log_info } from "./log";
import { watch_for_chat_updates } from "./update-bar";

log_info("chat frontend loaded", { url: window.location.href });
watch_for_chat_updates();

const root = document.querySelector<HTMLElement>("#app");
if (root === null) {
  log_error("the page has no #app element to mount the chat into");
  throw new Error("The page has no #app element to mount the chat into.");
}
void start(root);
