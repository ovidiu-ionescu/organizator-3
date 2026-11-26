import "./styles.css";

import { start } from "./app";
import { log_error, log_info } from "./log";

log_info("videocall frontend loaded", {
  url: window.location.href,
  secure: window.isSecureContext,
  media_devices: navigator.mediaDevices !== undefined,
});

const root = document.querySelector<HTMLElement>("#app");
if (root === null) {
  log_error("the page has no #app element to mount the video call into");
  throw new Error("The page has no #app element to mount the video call into.");
}
void start(root);
