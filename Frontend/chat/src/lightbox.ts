/**
 * A full-screen view of one attachment image.
 *
 * The message image used to open in a new tab. In an installed iOS PWA that tab has no browser
 * chrome and therefore no back button, so the reader could not return to the chat. This dialog
 * has a visible Close button, closes when the surrounding backdrop is tapped, and closes on
 * Escape. The link in the message keeps its href, so long-press/open-in-new-tab still works.
 */
import { button, el } from "./dom";

export function open_image(url: string, alt: string): void {
  const dialog = el("dialog", "image-lightbox");
  dialog.setAttribute("aria-label", alt === "" ? "Image" : alt);

  const image = el("img", "image-lightbox-image");
  image.src = url;
  image.alt = alt;

  const close = button("", "image-lightbox-close");
  close.setAttribute("aria-label", "Close image");
  close.title = "Close image";
  close.append(close_icon());
  close.addEventListener("click", () => dialog.close());

  dialog.append(close, image);
  dialog.addEventListener("click", (event) => {
    // Only the backdrop/letterbox; a tap on the picture itself is not a request to leave.
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") dialog.close();
  });
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);

  if (typeof dialog.showModal === "function") dialog.showModal();
  else dialog.setAttribute("open", "");
  close.focus();
}

/** The × drawn in the close button; inline so it takes the button's colour. */
function close_icon(): SVGSVGElement {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  svg.classList.add("image-lightbox-close-icon");
  const cross = document.createElementNS(namespace, "path");
  cross.setAttribute("d", "M6 6l12 12M18 6L6 18");
  cross.setAttribute("fill", "none");
  cross.setAttribute("stroke", "currentColor");
  cross.setAttribute("stroke-width", "2.5");
  cross.setAttribute("stroke-linecap", "round");
  svg.append(cross);
  return svg;
}
