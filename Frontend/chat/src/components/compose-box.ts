import { attachment_summary, first_image } from "../attachments";
import { media_url } from "../api";
import { clipboard_images } from "../clipboard-images";
import { button, el, format_size } from "../dom";
import { render_markdown } from "../markdown";
import { markdown_link_for_paste } from "../paste-link";
import { reply_label, reply_recipients } from "../state";
import type { ChatMessage, Contact } from "../types";
import { videocall_invite } from "../videocall-invite";

export interface SendRequest {
  body: string;
  recipients: string[];
  files: File[];
  replyToId: number | null;
}

/**
 * Where a message is written: the recipients it is addressed to, the body in markdown, the
 * files to attach and the message it answers, if any.
 *
 * It does not call the API. It dispatches `send` and leaves the page to create the message and
 * upload the files, so a failure can be shown without the text the reader typed being lost.
 */
export class ChatCompose extends HTMLElement {
  private contacts_value: Contact[] = [];
  private selected = new Set<string>();
  private favourites_only = false;
  private self_name = "";
  private files: File[] = [];
  private reply: ChatMessage | null = null;
  private busy = false;

  private readonly form: HTMLFormElement;
  private readonly chips: HTMLElement;
  private readonly picker: HTMLElement;
  private readonly picker_button: HTMLButtonElement;
  private readonly reply_area: HTMLElement;
  private readonly body: HTMLTextAreaElement;
  private readonly preview: HTMLElement;
  private readonly preview_button: HTMLButtonElement;
  private preview_visible = false;
  /** Blob URLs for the photos in the preview; revoked whenever the preview is redrawn. */
  private preview_urls: string[] = [];
  private readonly file_input: HTMLInputElement;
  private readonly camera_input: HTMLInputElement;
  private readonly gallery_input: HTMLInputElement;
  private readonly file_list: HTMLElement;
  private readonly send_button: HTMLButtonElement;
  private readonly status: HTMLElement;

  constructor() {
    super();

    this.form = el("form", "compose-form");
    this.form.autocomplete = "off";

    this.reply_area = el("div", "compose-reply");
    this.reply_area.hidden = true;

    const to_row = el("div", "compose-to");
    this.chips = el("span", "compose-chips");
    this.picker_button = button("Add recipient", "compose-add");
    this.picker = el("div", "contact-picker");
    this.picker.hidden = true;
    this.picker_button.setAttribute("aria-expanded", "false");
    this.preview_button = button("Preview", "compose-preview-toggle");
    this.preview_button.setAttribute("aria-expanded", "false");
    to_row.append(
      el("span", "compose-label", "To"),
      this.chips,
      this.picker_button,
      this.preview_button,
    );
    // The reply banner was created above but never attached, which is why choosing Reply moved
    // the focus and showed nothing. It belongs at the top of the form, above the recipients.
    this.form.append(this.reply_area, to_row, this.picker);

    this.body = el("textarea", "compose-body");
    this.body.rows = 4;
    this.body.placeholder = "Write a message — markdown is supported";
    this.body.setAttribute("aria-label", "Message");

    this.send_button = button("", "compose-send", "submit");
    this.send_button.disabled = true;
    this.send_button.setAttribute("aria-label", "Send");
    this.send_button.title = "Send";
    this.send_button.append(send_arrow());

    const editor = el("div", "compose-editor");
    editor.append(this.body, this.send_button);
    this.form.append(editor);

    this.preview = el("div", "compose-preview");
    this.preview.hidden = true;
    this.preview.setAttribute("aria-live", "polite");
    this.form.append(this.preview);

    this.file_list = el("ul", "compose-files");
    const attach_row = el("div", "compose-attach");

    // The inputs have to be in the document: a label pointing at a detached input has no
    // control to open. They are visually hidden and opened by a normal button, so the controls
    // are reachable from the keyboard as well.
    this.file_input = el("input");
    this.file_input.type = "file";
    this.file_input.multiple = true;
    this.file_input.className = "visually-hidden";

    this.camera_input = el("input");
    this.camera_input.type = "file";
    this.camera_input.accept = "image/*";
    // The rear camera, where the browser honours capture. On a phone this opens the camera
    // directly; the gallery input below has no capture and opens the photo picker.
    this.camera_input.setAttribute("capture", "environment");
    this.camera_input.className = "visually-hidden";

    this.gallery_input = el("input");
    this.gallery_input.type = "file";
    this.gallery_input.accept = "image/*";
    this.gallery_input.multiple = true;
    this.gallery_input.className = "visually-hidden";

    const attach_button = attach_icon_button("Attach files", PAPERCLIP_PATH);
    const camera_button = attach_icon_button("Take photo", CAMERA_PATH, "compose-camera");
    const gallery_button = attach_icon_button("Choose photo", IMAGE_PATH);
    attach_button.addEventListener("click", () => this.file_input.click());
    camera_button.addEventListener("click", () => this.camera_input.click());
    gallery_button.addEventListener("click", () => this.gallery_input.click());

    const invite_button = attach_icon_button("Video call invite", VIDEO_PATH);
    invite_button.addEventListener("click", () => {
      const invite = videocall_invite(crypto.randomUUID(), window.location.origin);
      insert_text(this.body, invite);
      this.body.focus();
    });

    attach_row.append(
      this.file_input,
      this.camera_input,
      this.gallery_input,
      attach_button,
      camera_button,
      gallery_button,
      invite_button,
    );
    this.form.append(attach_row, this.file_list);

    this.status = el("p", "compose-status");
    this.status.setAttribute("role", "status");
    this.status.setAttribute("aria-live", "polite");

    this.form.append(this.status);

    this.wire();
    this.render_chips();
    this.render_files();
  }

  // Attaching the form is deferred: a custom element constructor that adds attributes or
  // children is refused with NotSupportedError. The pieces above are detached, which is allowed.
  connectedCallback(): void {
    this.classList.add("chat-compose");
    if (this.form.parentElement !== this) this.append(this.form);
  }

  set contacts(value: Contact[]) {
    this.contacts_value = value;
    this.render_picker();
  }

  /** Whether the recipient picker offers only the reader's favourites. */
  set favouritesOnly(value: boolean) {
    this.favourites_only = value;
    this.render_picker();
  }

  set selfName(value: string) {
    this.self_name = value;
  }

  /**
   * The recipients a fresh message starts with. It is ignored while a reply or a draft with
   * content is open: those belong to the reader, and changing the conversation filter must not
   * move their destination underneath them.
   */
  set defaultRecipients(value: string[]) {
    if (this.reply !== null) return;
    if (this.body.value.trim() !== "" || this.files.length > 0) return;

    const wanted = [...new Set(value)]
      .filter((name) => name !== this.self_name)
      .sort();
    const current = [...this.selected].sort();
    if (
      wanted.length === current.length &&
      wanted.every((name, index) => name === current[index])
    ) {
      return;
    }
    this.selected = new Set(wanted);
    this.render_chips();
    this.render_picker();
    this.show_status("", false);
  }

  set replyTo(value: ChatMessage | null) {
    this.reply = value;
    if (value !== null) {
      // A reply addresses the conversation it answers; the reader can still change the list.
      // For a message they sent this is everyone it went to, and for one they received it is
      // the sender (the database keeps the other recipients of somebody else's message private).
      this.selected = new Set(reply_recipients(value, this.self_name));
      this.render_chips();
      this.render_picker();
      this.show_status("", false);
    }
    this.render_reply();
  }

  set busy_now(value: boolean) {
    this.busy = value;
    this.send_button.disabled = value || this.files.length === 0 && this.body.value.trim() === "";
    // The button shows an arrow, so its state is spoken by the accessible name instead.
    this.send_button.setAttribute("aria-label", value ? "Sending…" : "Send");
    this.send_button.title = value ? "Sending…" : "Send";
    this.body.setAttribute("aria-busy", String(value));
  }

  show_status(text: string, error: boolean): void {
    this.status.textContent = text;
    this.status.classList.toggle("error", error);
  }

  /**
   * Attach files handed to the compose box from outside it: the ones pasted into the message,
   * and the images shared into the chat from another app on the phone.
   */
  add_files(files: File[]): void {
    if (files.length === 0) return;
    this.files = [...this.files, ...files];
    this.render_files();
    if (this.preview_visible) this.render_preview();
    this.update_send_state();
  }

  clear(): void {
    this.selected.clear();
    this.files = [];
    this.reply = null;
    this.body.value = "";
    this.file_input.value = "";
    this.camera_input.value = "";
    this.gallery_input.value = "";
    this.preview_visible = false;
    this.preview.hidden = true;
    this.clear_preview_urls();
    this.preview.replaceChildren();
    this.preview_button.setAttribute("aria-expanded", "false");
    this.preview_button.textContent = "Preview";
    this.status.textContent = "";
    this.status.classList.remove("error");
    this.render_chips();
    this.render_files();
    this.render_reply();
    this.picker.hidden = true;
    this.picker_button.setAttribute("aria-expanded", "false");
    this.update_send_state();
  }

  override focus(options?: FocusOptions): void {
    this.body.focus(options);
  }

  private wire(): void {
    this.form.addEventListener("submit", (event) => {
      event.preventDefault();
      this.submit();
    });

    this.preview_button.addEventListener("click", () => {
      this.preview_visible = !this.preview_visible;
      this.preview.hidden = !this.preview_visible;
      this.preview_button.setAttribute("aria-expanded", String(this.preview_visible));
      this.preview_button.textContent = this.preview_visible ? "Hide preview" : "Preview";
      if (this.preview_visible) this.render_preview();
      else this.clear_preview_urls();
    });

    this.body.addEventListener("input", () => {
      this.update_send_state();
      if (this.preview_visible) this.render_preview();
    });
    this.body.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        this.submit();
      }
    });
    this.body.addEventListener("paste", (event) => this.handle_paste(event));

    this.picker_button.addEventListener("click", () => {
      this.picker.hidden = !this.picker.hidden;
      this.picker_button.setAttribute("aria-expanded", String(!this.picker.hidden));
      if (!this.picker.hidden) this.render_picker();
    });

    for (const input of [this.file_input, this.camera_input, this.gallery_input]) {
      input.addEventListener("change", () => {
        // Clearing lets the same photo be chosen again after removing it.
        this.add_files(Array.from(input.files ?? []));
        input.value = "";
      });
    }
  }

  disconnectedCallback(): void {
    this.clear_preview_urls();
  }

  /**
   * A pasted image — a screenshot or a picture copied in another app — is attached to the
   * message, the same as one chosen with "Choose photo". Otherwise a clipboard holding only a
   * URL becomes a markdown link, the way the memo editor does it; prose that happens to
   * contain a URL is left to the browser.
   */
  private handle_paste(event: ClipboardEvent): void {
    const clipboard = event.clipboardData;
    if (!clipboard) return;

    const images = clipboard_images(clipboard);
    if (images.length > 0) {
      event.preventDefault();
      this.add_files(images);
      return;
    }

    const text = clipboard.getData("text/plain");
    const link = markdown_link_for_paste(text);
    if (link === null) return;
    event.preventDefault();
    insert_text(this.body, link);
  }

  private submit(): void {
    if (this.busy) return;
    const body = this.body.value;
    if (this.selected.size === 0) {
      this.show_status("Choose at least one recipient.", true);
      return;
    }
    if (body.trim() === "" && this.files.length === 0) {
      this.show_status("Write a message or attach a file.", true);
      return;
    }
    this.show_status("", false);
    this.dispatchEvent(
      new CustomEvent<SendRequest>("send", {
        detail: {
          body,
          recipients: [...this.selected].sort(),
          files: [...this.files],
          replyToId: this.reply?.id ?? null,
        },
        bubbles: true,
        composed: true,
      }),
    );
  }

  /**
   * The message as the recipients will see it: the body through the same wasm renderer they
   * use, followed by the photos and files that will travel with it. A photo is previewed from
   * a blob URL because it has not been uploaded yet — the message does not exist — so there is
   * no /chat/api/media address to point at.
   */
  private render_preview(): void {
    this.clear_preview_urls();
    const parts: HTMLElement[] = [];

    if (this.body.value.trim() !== "") {
      const body = el("div", "compose-preview-body");
      const html = render_markdown(this.body.value);
      if (html === null) body.textContent = this.body.value;
      else body.innerHTML = html;
      parts.push(body);
    }

    if (this.files.length > 0) {
      const files = el("ul", "compose-preview-files");
      for (const file of this.files) {
        const item = el("li", "compose-preview-file");
        if (is_image(file)) {
          const url = URL.createObjectURL(file);
          this.preview_urls.push(url);
          const image = el("img", "compose-preview-photo");
          image.src = url;
          image.alt = file.name;
          image.loading = "lazy";
          item.append(image);
        }
        item.append(
          el("span", "compose-preview-name", `${file.name} · ${format_size(file.size)}`),
        );
        files.append(item);
      }
      parts.push(files);
    }

    if (parts.length === 0) {
      parts.push(el("p", "compose-preview-empty", "Nothing to preview yet."));
    }
    this.preview.replaceChildren(...parts);
  }

  private clear_preview_urls(): void {
    for (const url of this.preview_urls) URL.revokeObjectURL(url);
    this.preview_urls = [];
  }

  private update_send_state(): void {
    this.send_button.disabled =
      this.busy || (this.body.value.trim() === "" && this.files.length === 0);
  }

  private render_chips(): void {
    this.chips.replaceChildren();
    for (const name of [...this.selected].sort()) {
      const chip = el("span", "compose-chip");
      const remove = button("×", "compose-chip-remove");
      remove.setAttribute("aria-label", `Remove ${name}`);
      remove.addEventListener("click", () => {
        this.selected.delete(name);
        this.render_chips();
        this.render_picker();
      });
      chip.append(el("span", "", name), remove);
      this.chips.append(chip);
    }
    if (this.selected.size === 0) {
      this.chips.append(el("span", "compose-placeholder", "choose recipients"));
    }
  }

  private render_picker(): void {
    this.picker.replaceChildren();
    const available = this.contacts_value.filter(
      (contact) =>
        !this.selected.has(contact.name) &&
        (!this.favourites_only || contact.favourite),
    );
    if (available.length === 0) {
      this.picker.append(
        el(
          "p",
          "contact-picker-empty",
          this.favourites_only
            ? "No favourite contacts left to add. Choose All in the contact list to see everyone."
            : "No other chat contacts.",
        ),
      );
      return;
    }
    for (const contact of available) {
      const choice = button(contact.name, "contact-choice");
      choice.addEventListener("click", () => {
        this.selected.add(contact.name);
        this.render_chips();
        this.render_picker();
        this.show_status("", false);
      });
      this.picker.append(choice);
    }
  }

  private render_files(): void {
    this.file_list.replaceChildren();
    for (const file of this.files) {
      const item = el("li", "compose-file");
      const remove = button("×", "compose-file-remove");
      remove.setAttribute("aria-label", `Remove ${file.name}`);
      remove.addEventListener("click", () => {
        this.files = this.files.filter((candidate) => candidate !== file);
        this.render_files();
        if (this.preview_visible) this.render_preview();
        this.update_send_state();
      });
      item.append(
        el("span", "compose-file-name", file.name),
        el("span", "compose-file-size", format_size(file.size)),
        remove,
      );
      this.file_list.append(item);
    }
  }

  private render_reply(): void {
    this.reply_area.replaceChildren();
    this.reply_area.hidden = this.reply === null;
    if (this.reply === null) return;

    const reply = this.reply;
    const image = reply.deleted ? null : first_image(reply.attachments);
    if (image !== null) {
      const thumb = el("img", "compose-reply-thumb");
      thumb.src = media_url(image.id);
      thumb.alt = image.filename;
      this.reply_area.append(thumb);
    }
    const text = el("span", "compose-reply-text");
    text.append(`Replying to ${reply_label(reply, this.self_name)}: `);
    const body = el("span", "compose-reply-body");
    if (reply.deleted) {
      body.textContent = "a deleted message";
    } else {
      const html = render_markdown(reply.body);
      if (html !== null && reply.body.trim() !== "") {
        body.innerHTML = html;
      } else if (reply.body.trim() !== "") {
        body.textContent = reply.body.replace(/\s+/g, " ").trim();
      } else {
        // An image-only message has no text to quote; say what it is so the reply has a subject.
        body.textContent = attachment_summary(reply.attachments) || "an empty message";
      }
    }
    text.append(body);
    const cancel = button("×", "compose-reply-cancel");
    cancel.setAttribute("aria-label", "Stop replying");
    cancel.addEventListener("click", () => {
      this.reply = null;
      this.render_reply();
    });
    this.reply_area.append(text, cancel);
  }
}

/**
 * Replace the selection with text and raise the input event. Writing the value in code raises
 * none by itself, and the send button and preview read the event.
 */
function insert_text(textarea: HTMLTextAreaElement, text: string): void {
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const value = textarea.value;
  textarea.value = `${value.slice(0, start)}${text}${value.slice(end)}`;
  textarea.selectionStart = start;
  textarea.selectionEnd = start + text.length;
  textarea.dispatchEvent(new Event("input"));
}

// The icons on the attachment row: 24-unit outlines, drawn in currentColor so they take the
// button's colour in either theme.
const PAPERCLIP_PATH =
  "M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48";
const CAMERA_PATH =
  "M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2zM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0z";
const IMAGE_PATH =
  "M19 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2zM8.5 10a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM21 15l-5-5L5 21";
const VIDEO_PATH =
  "M23 7l-7 5 7 5V7zM14 5H3a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2z";

/** A square icon button with its wording kept for assistive technology and as a tooltip. */
function attach_icon_button(
  label: string,
  path: string,
  extra_class = "",
): HTMLButtonElement {
  const control = button(
    "",
    `button compose-attach-label${extra_class === "" ? "" : ` ${extra_class}`}`,
  );
  control.setAttribute("aria-label", label);
  control.title = label;
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  svg.classList.add("compose-attach-icon");
  const outline = document.createElementNS(namespace, "path");
  outline.setAttribute("d", path);
  outline.setAttribute("fill", "none");
  outline.setAttribute("stroke", "currentColor");
  outline.setAttribute("stroke-width", "2");
  outline.setAttribute("stroke-linecap", "round");
  outline.setAttribute("stroke-linejoin", "round");
  svg.append(outline);
  control.append(svg);
  return control;
}

/** The arrow drawn inside the send button; inline so it takes the button's colour. */
function send_arrow(): SVGSVGElement {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  svg.classList.add("compose-send-icon");
  const arrow = document.createElementNS(namespace, "path");
  arrow.setAttribute("d", "M3 12h17M12 5l7 7-7 7");
  arrow.setAttribute("fill", "none");
  arrow.setAttribute("stroke", "currentColor");
  arrow.setAttribute("stroke-width", "3");
  arrow.setAttribute("stroke-linecap", "round");
  arrow.setAttribute("stroke-linejoin", "round");
  svg.append(arrow);
  return svg;
}

/** A file the browser can be asked to draw as a photo, by declared type or by its extension. */
function is_image(file: File): boolean {
  if (file.type.startsWith("image/")) return true;
  return (
    file.type === "" &&
    /\.(png|jpe?g|gif|webp|avif|heic|heif|bmp)$/i.test(file.name)
  );
}

if (!customElements.get("chat-compose")) {
  customElements.define("chat-compose", ChatCompose);
}
