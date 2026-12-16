import { attachment_summary, first_image, is_previewable_image } from "../attachments";
import { button, el, format_size, format_time } from "../dom";
import { render_markdown } from "../markdown";
import { media_url } from "../api";
import { reacted_with, read_summary } from "../state";
import type { Attachment, ChatMessage, ReplyRef } from "../types";

const REACTION_CHOICES = ["👍", "❤️", "😂", "😮", "😢", "🎉"];

/**
 * One message in the list.
 *
 * The element owns nothing but its own markup: every action is a bubbling CustomEvent the page
 * handles with the API, so the item never has to know whether a socket is open or who else is
 * in the conversation. A body is rendered as markdown through the wasm module and only that
 * module's sanitised output goes into innerHTML.
 */
export class ChatMessageItem extends HTMLElement {
  private current: ChatMessage | null = null;
  private self_name = "";
  private editing = false;

  // A custom element constructor may not add attributes or children; the browser refuses it
  // with NotSupportedError ("Operation is not supported"). The class belongs in the callback
  // that runs once the element is in the document.
  connectedCallback(): void {
    this.classList.add("message-item");
    this.render();
  }

  set message(value: ChatMessage) {
    this.current = value;
    this.editing = false;
    this.render();
  }

  set selfName(value: string) {
    this.self_name = value;
    this.render();
  }

  private emit(name: string, detail?: unknown): void {
    this.dispatchEvent(new CustomEvent(name, { detail, bubbles: true, composed: true }));
  }

  private is_mine(message: ChatMessage): boolean {
    return message.sender.name === this.self_name;
  }

  private render(): void {
    const message = this.current;
    if (message === null) {
      this.replaceChildren();
      return;
    }
    const mine = this.is_mine(message);
    this.classList.toggle("mine", mine);
    this.classList.toggle("deleted", message.deleted);

    const article = el("article", "message");
    article.setAttribute(
      "aria-label",
      `Message from ${mine ? "you" : message.sender.name}`,
    );

    const header = el("header", "message-header");
    header.append(
      el("span", "message-sender", mine ? "You" : message.sender.name),
      el("time", "message-time", format_time(message.createdAt)),
    );
    if (message.editedAt !== null) header.append(el("span", "message-edited", "edited"));
    article.append(header);

    const original_id = message.replyTo?.id ?? message.replyToId;
    if (original_id !== null) {
      // A div rather than a button: the quoted parent is rendered markdown and can contain
      // links, which a button would swallow. Everything except a link follows the quote.
      const quote = el("div", "message-reply");
      quote.setAttribute("role", "button");
      quote.setAttribute("tabindex", "0");
      quote.setAttribute("aria-label", "Go to the message this replies to");
      if (message.replyTo !== null) {
        const reply = message.replyTo;
        quote.append(el("span", "reply-sender", `${reply.sender} wrote:`));
        const image = reply.deleted ? null : first_image(reply.attachments);
        if (image !== null) {
          const thumb = el("img", "reply-thumb");
          thumb.src = media_url(image.id);
          thumb.alt = image.filename;
          thumb.loading = "lazy";
          quote.append(thumb);
        }
        quote.append(this.reply_body(reply));
      } else {
        // The database keeps the original of somebody else's message out of a recipient's view;
        // the id is enough to ask for it when the quote is chosen.
        quote.append(
          el("span", "reply-sender", "In reply to a message"),
          el("span", "reply-body", `#${original_id}`),
        );
      }
      quote.addEventListener("click", (event) => {
        if (inside_link(event.target)) return;
        this.emit("jump-to-message", original_id);
      });
      quote.addEventListener("keydown", (event) => {
        if (inside_link(event.target)) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          this.emit("jump-to-message", original_id);
        }
      });
      article.append(quote);
    }

    if (message.deleted) {
      article.append(el("p", "message-deleted", "This message was deleted."));
    } else {
      if (this.editing) {
        article.append(this.edit_form(message));
      } else {
        const body = el("div", "message-body");
        const html = render_markdown(message.body);
        if (html === null) body.textContent = message.body;
        else body.innerHTML = html;
        if (message.body.trim() !== "") article.append(body);
      }
      if (message.attachments.length > 0) {
        article.append(this.attachment_list(message.attachments));
      }
      if (message.reactions.length > 0) {
        article.append(this.reaction_list(message));
      }
    }

    const actions = el("footer", "message-actions");
    if (!message.deleted) {
      const reply = button("Reply", "message-action");
      reply.addEventListener("click", () => this.emit("reply", { message }));
      actions.append(reply);

      if (mine) {
        const edit = button("Edit", "message-action");
        edit.addEventListener("click", () => {
          this.editing = true;
          this.render();
        });
        const remove = button("Delete", "message-action danger");
        remove.addEventListener("click", () => this.emit("delete", { message }));
        actions.append(edit, remove);
      }

      actions.append(this.reaction_picker(message));
    }

    if (mine && !message.deleted) {
      const summary = read_summary(message);
      if (summary !== "") actions.append(el("span", "read-summary", summary));
    }
    if (actions.childElementCount > 0) article.append(actions);

    this.replaceChildren(article);
  }

  /** The parent message as the reader sees it, rendered the same way as a message body. */
  private reply_body(reply: ReplyRef): HTMLElement {
    const body = el("div", "reply-body");
    if (reply.deleted) {
      body.textContent = "a deleted message";
      return body;
    }
    const html = render_markdown(reply.body);
    if (html !== null && reply.body.trim() !== "") {
      body.innerHTML = html;
    } else if (reply.body.trim() !== "") {
      body.textContent = reply.body;
    } else {
      body.textContent = attachment_summary(reply.attachments) || "an empty message";
    }
    return body;
  }

  private edit_form(message: ChatMessage): HTMLElement {
    const form = el("form", "message-edit");
    const textarea = el("textarea", "message-edit-body");
    textarea.value = message.body;
    textarea.rows = 4;
    textarea.setAttribute("aria-label", `Edit your message`);
    form.append(textarea);

    const actions = el("div", "message-edit-actions");
    const save = button("Save", "button primary", "submit");
    const cancel = button("Cancel", "button");
    actions.append(save, cancel);
    form.append(actions);

    form.addEventListener("submit", (event) => {
      event.preventDefault();
      this.emit("edit-save", { message, body: textarea.value });
    });
    cancel.addEventListener("click", () => {
      this.editing = false;
      this.render();
    });
    textarea.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        this.editing = false;
        this.render();
      } else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        this.emit("edit-save", { message, body: textarea.value });
      }
    });
    textarea.focus();
    return form;
  }

  private attachment_list(attachments: Attachment[]): HTMLElement {
    const list = el("ul", "attachment-list");
    for (const attachment of attachments) {
      const item = el("li", "attachment");
      const url = media_url(attachment.id);
      if (is_previewable_image(attachment)) {
        const link = el("a", "attachment-image");
        link.href = url;
        link.target = "_blank";
        link.rel = "noreferrer";
        link.addEventListener("click", (event) => {
          // In an installed iOS PWA a new tab is the app itself, with no browser controls and
          // no way back. The page's own viewer closes; the href stays for open-in-new-tab.
          event.preventDefault();
          this.dispatchEvent(
            new CustomEvent<{ url: string; alt: string }>("view-image", {
              detail: { url, alt: attachment.filename },
              bubbles: true,
              composed: true,
            }),
          );
        });
        const image = el("img");
        image.src = url;
        image.alt = attachment.filename;
        image.loading = "lazy";
        link.append(image);
        item.append(link);
      } else {
        const link = el("a", "attachment-file");
        link.href = url;
        link.target = "_blank";
        link.rel = "noreferrer";
        link.download = attachment.filename;
        link.textContent = attachment.filename;
        item.append(link);
      }
      item.append(el("span", "attachment-size", format_size(attachment.sizeBytes)));

      if (attachment.mimeType.startsWith("text/")) {
        item.append(this.text_preview(attachment));
      }
      list.append(item);
    }
    return list;
  }

  /**
   * A text file's first few thousand characters, fetched only when the reader asks for it.
   * The request carries the cookie like any other and is refused by the same RLS rule.
   */
  private text_preview(attachment: Attachment): HTMLElement {
    const details = el("details", "attachment-preview");
    details.append(el("summary", "", "Preview"));
    const body = el("pre", "attachment-preview-body");
    body.textContent = "Loading…";
    details.append(body);

    let loaded = false;
    details.addEventListener("toggle", () => {
      if (!details.open || loaded) return;
      loaded = true;
      fetch(media_url(attachment.id), { credentials: "include" })
        .then((response) =>
          response.ok ? response.text() : Promise.reject(new Error(String(response.status))),
        )
        .then((text) => {
          body.textContent = text.slice(0, 4000);
        })
        .catch(() => {
          body.textContent = "Could not load the preview.";
        });
    });
    return details;
  }

  private reaction_list(message: ChatMessage): HTMLElement {
    const list = el("ul", "reaction-list");
    for (const reaction of message.reactions) {
      const item = el("li");
      const chip = button("", "reaction-chip");
      chip.append(
        el("span", "reaction-emoji", reaction.emoji),
        el("span", "reaction-count", String(reaction.users.length)),
      );
      chip.setAttribute(
        "aria-label",
        `${reaction.emoji} ${reaction.users.map((user) => user.name).join(", ")}`,
      );
      chip.setAttribute(
        "aria-pressed",
        reacted_with(message, reaction.emoji, this.self_name) ? "true" : "false",
      );
      chip.classList.toggle(
        "mine",
        reacted_with(message, reaction.emoji, this.self_name),
      );
      chip.title = reaction.users.map((user) => user.name).join(", ");
      chip.addEventListener("click", () =>
        this.emit("toggle-reaction", { message, emoji: reaction.emoji }),
      );
      item.append(chip);
      list.append(item);
    }
    return list;
  }

  private reaction_picker(message: ChatMessage): HTMLElement {
    const holder = el("span", "reaction-picker");
    const open = button("+", "message-action reaction-open");
    open.setAttribute("aria-label", "Add a reaction");
    open.setAttribute("aria-expanded", "false");
    const palette = el("span", "reaction-palette");
    palette.hidden = true;
    for (const emoji of REACTION_CHOICES) {
      const choice = button(emoji, "reaction-choice");
      choice.setAttribute("aria-label", `React with ${emoji}`);
      choice.addEventListener("click", () => {
        palette.hidden = true;
        open.setAttribute("aria-expanded", "false");
        this.emit("react", { message, emoji });
      });
      palette.append(choice);
    }
    open.addEventListener("click", () => {
      palette.hidden = !palette.hidden;
      open.setAttribute("aria-expanded", String(!palette.hidden));
    });
    holder.append(open, palette);
    return holder;
  }
}

/** A click or key press on a link inside the quote belongs to the link, not the jump. */
function inside_link(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest("a") !== null;
}

if (!customElements.get("chat-message-item")) {
  customElements.define("chat-message-item", ChatMessageItem);
}
