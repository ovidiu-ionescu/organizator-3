import {
  ApiError,
  add_reaction,
  delete_message,
  edit_message,
  fetch_contacts,
  fetch_message,
  fetch_messages,
  fetch_preferences,
  fetch_push_key,
  forget_push_subscription,
  mark_read,
  mute_notifications,
  remove_reaction,
  save_preferences,
  save_push_subscription,
  send_message,
  set_favourite,
  unmute_notifications,
  upload_attachment,
} from "./api";
import { open_app_menu } from "./app-menu";
import { fetch_me, go_to_login } from "./auth";
import { ChatCompose } from "./components/compose-box";
import type { SendRequest } from "./components/compose-box";
import { ChatContacts } from "./components/contact-list";
import type { ContactMode } from "./components/contact-list";
import { ChatMessageItem } from "./components/message-item";
import { MuteDialog, format_muted_until } from "./components/mute-dialog";
import type { MuteRequest } from "./components/mute-dialog";
import { SettingsPanel } from "./components/settings-panel";
import type { PreferencesRequest } from "./components/settings-panel";
import { button, el } from "./dom";
import { default_recipients } from "./destinations";
import { empty_filters, filter_is_active, matches_filters } from "./filters";
import type { Filters } from "./filters";
import { open_image } from "./lightbox";
import { shared_id_from_url, take_shared_files } from "./share-target";
import { log_error, log_info, log_warn } from "./log";
import { load_markdown } from "./markdown";
import { NOTIFICATION_BADGE, NOTIFICATION_ICON } from "./notification-assets";
import { first_unread_id, mark_own_read, reacted_with, unread_ids, upsert_message } from "./state";
import type { ChatMessage, Contact, Preferences, ServerEvent } from "./types";
import { ChatSocket, socket_url } from "./ws";

declare global {
  interface HTMLElementTagNameMap {
    "chat-compose": ChatCompose;
    "chat-contacts": ChatContacts;
    "chat-message-item": ChatMessageItem;
    "chat-mute": MuteDialog;
    "chat-settings": SettingsPanel;
  }
}

const HISTORY_PAGE = 100;
const SEARCH_DEBOUNCE_MS = 350;
const READ_DEBOUNCE_MS = 250;

const DEFAULT_PREFERENCES: Preferences = {
  method: "web",
  frequency: "instant",
  email: null,
  mutedUntil: null,
};

export async function start(root: HTMLElement): Promise<void> {
  root.replaceChildren(el("p", "boot", "Checking your session…"));
  const me = await fetch_me();
  switch (me.kind) {
    case "unauthenticated":
      go_to_login();
      return;
    case "error":
      log_error("chat could not start", me.message);
      show_boot_error(root, me.message);
      return;
    case "ok": {
      // The markdown renderer is started before the first message is drawn, so a body never
      // flashes as text. A failure is not fatal: the page shows the markdown as written.
      try {
        await load_markdown();
      } catch (error) {
        log_warn("markdown renderer did not load; showing message text", error);
      }
      const app = new ChatApplication(root, me.name);
      await app.start();
    }
  }
}

class ChatApplication {
  private readonly root: HTMLElement;
  private readonly self_name: string;

  private contacts: Contact[] = [];
  private contacts_mode: ContactMode = "all";
  private preferences: Preferences = DEFAULT_PREFERENCES;
  /** True once this browser has a push subscription; the page then leaves notifications to it. */
  private push_active = false;
  private filters: Filters = empty_filters();
  /** The recipients of the last sent message, offered as a default for five minutes. */
  private last_destination: string[] = [];
  private last_destination_at = 0;
  private messages: ChatMessage[] = [];
  private socket: ChatSocket | null = null;
  private ever_connected = false;
  private read_timer: number | null = null;
  private search_timer: number | null = null;
  private mute_timer: number | null = null;
  private opening_scroll_cancel: (() => void) | null = null;

  private readonly contacts_list: ChatContacts;
  private readonly compose: ChatCompose;
  private readonly settings: SettingsPanel;
  private readonly mute_dialog: MuteDialog;
  private readonly mute_button: HTMLButtonElement;
  private readonly message_list: HTMLElement;
  private readonly load_more: HTMLButtonElement;
  private readonly status_line: HTMLElement;
  private readonly connection_line: HTMLElement;
  private readonly toolbar: HTMLElement;
  private readonly filters_button: HTMLButtonElement;
  private readonly search: HTMLInputElement;
  private readonly sender_select: HTMLSelectElement;
  private readonly recipient_select: HTMLSelectElement;
  private readonly from_input: HTMLInputElement;
  private readonly to_input: HTMLInputElement;

  constructor(root: HTMLElement, self_name: string) {
    this.root = root;
    this.self_name = self_name;

    const shell = el("div", "chat-shell");
    const header = el("header", "chat-header");
    this.connection_line = el("span", "connection", "Connecting…");
    this.filters_button = button("", "button filters-open");
    this.filters_button.setAttribute("aria-label", "Search and filters");
    this.filters_button.setAttribute("aria-expanded", "false");
    this.filters_button.setAttribute("aria-controls", "chat-filters");
    const search_icon = el("img", "header-icon");
    search_icon.src = "/images/ic_search_48px.svg";
    search_icon.alt = "";
    this.filters_button.append(search_icon);
    this.mute_button = button("", "button header-mute");
    this.mute_button.setAttribute("aria-haspopup", "dialog");
    this.mute_button.append(mute_icon());
    this.mute_button.setAttribute("aria-label", "Mute notifications");
    this.mute_button.title = "Mute notifications";
    const settings_button = button("Notifications", "button settings-open");
    const menu_button = button("⋮", "button menu-open");
    menu_button.setAttribute("aria-label", "More");
    menu_button.setAttribute("aria-haspopup", "dialog");
    const actions = el("div", "header-actions");
    actions.append(this.filters_button, this.mute_button, settings_button, menu_button);
    header.append(
      el("h1", "chat-title", "Chat"),
      this.connection_line,
      actions,
    );

    this.search = el("input", "field chat-search");
    this.search.type = "search";
    this.search.placeholder = "Search messages";
    this.search.setAttribute("aria-label", "Search messages");
    this.sender_select = el("select", "field");
    this.sender_select.setAttribute("aria-label", "Filter by sender");
    this.recipient_select = el("select", "field");
    this.recipient_select.setAttribute("aria-label", "Filter by recipient");
    this.from_input = el("input", "field");
    this.from_input.type = "date";
    this.from_input.setAttribute("aria-label", "Messages since");
    this.to_input = el("input", "field");
    this.to_input.type = "date";
    this.to_input.setAttribute("aria-label", "Messages until");
    const clear = button("Clear", "button");
    clear.addEventListener("click", () => this.clear_filters());

    this.toolbar = el("div", "chat-toolbar");
    this.toolbar.id = "chat-filters";
    this.toolbar.append(
      labelled("Search", this.search),
      labelled("From", this.sender_select),
      labelled("To", this.recipient_select),
      labelled("Since", this.from_input),
      labelled("Until", this.to_input),
      clear,
    );

    this.status_line = el("p", "chat-status");
    this.status_line.setAttribute("role", "status");
    this.status_line.setAttribute("aria-live", "polite");

    this.contacts_list = document.createElement("chat-contacts");
    this.message_list = el("div", "message-list");
    this.message_list.setAttribute("role", "log");
    this.message_list.setAttribute("aria-live", "polite");
    this.message_list.setAttribute("aria-relevant", "additions");

    this.load_more = button("Load older messages", "button load-more");
    this.load_more.hidden = true;

    this.compose = document.createElement("chat-compose");
    this.compose.selfName = self_name;
    this.settings = document.createElement("chat-settings");
    this.mute_dialog = document.createElement("chat-mute");

    const conversation = el("section", "conversation");
    conversation.setAttribute("aria-label", "Messages");
    // Newest is at the bottom, so "older" is above the list, where the reader scrolls to reach
    // it, rather than after the newest message.
    conversation.append(this.load_more, this.message_list, this.compose);

    const main = el("div", "chat-main");
    main.append(this.contacts_list, conversation);
    shell.append(header, this.toolbar, this.status_line, main, this.settings, this.mute_dialog);
    root.replaceChildren(shell);

    this.wire(settings_button, menu_button);
  }

  async start(): Promise<void> {
    try {
      const [contacts, preferences] = await Promise.all([
        fetch_contacts(),
        fetch_preferences(),
      ]);
      this.contacts = contacts;
      this.preferences = preferences;
      this.contacts_mode = contacts.some((contact) => contact.favourite)
        ? "favourites"
        : "all";
      this.contacts_list.contacts_now = contacts;
      this.contacts_list.contact_mode = this.contacts_mode;
      this.apply_preferences(preferences);
      this.compose.contacts = contacts;
      this.compose.favouritesOnly = this.contacts_mode === "favourites";
      this.fill_selects();
      this.apply_default_recipients();
      void this.enable_push();
    } catch (error) {
      this.handle_start_error(error);
      return;
    }

    await this.load_messages(undefined, true);
    await this.attach_shared_files();
    this.connect_socket();
    log_info("chat ready", { user: this.self_name, contacts: this.contacts.length });
  }

  /**
   * An image shared from another app landed here as /chat/?share=<id>: the worker stored it in
   * a Cache, and this puts it in the compose box so the reader only has to choose recipients.
   * The id is taken out of the address afterwards, so a reload does not ask for a share that
   * has already been consumed.
   */
  private async attach_shared_files(): Promise<void> {
    const id = shared_id_from_url(window.location.search);
    if (id === null) return;
    const url = new URL(window.location.href);
    url.searchParams.delete("share");
    window.history.replaceState(null, "", url);
    const files = await take_shared_files(id);
    if (files.length === 0) {
      this.show_status(
        "The shared image could not be read. Choose it with “Choose photo” instead.",
        true,
      );
      return;
    }
    this.compose.add_files(files);
    this.compose.focus();
    this.show_status(
      files.length === 1
        ? "Shared image attached."
        : `${files.length} shared images attached.`,
      false,
    );
  }

  private wire(
    settings_button: HTMLButtonElement,
    menu_button: HTMLButtonElement,
  ): void {
    settings_button.addEventListener("click", () => this.settings.open());
    this.mute_button.addEventListener("click", () => this.mute_dialog.open());
    this.mute_dialog.addEventListener("mute-notifications", (event) => {
      const { minutes } = (event as CustomEvent<MuteRequest>).detail;
      void this.mute_for(minutes);
    });
    this.mute_dialog.addEventListener("unmute-notifications", () => {
      void this.unmute_now();
    });
    menu_button.addEventListener("click", () => open_app_menu());
    this.filters_button.addEventListener("click", () => {
      const open = this.toolbar.classList.toggle("open");
      this.filters_button.setAttribute("aria-expanded", String(open));
      if (open) {
        // On a phone the toolbar was display:none and its controls had no layout; focus the
        // first one so opening it is also the keyboard's way in.
        this.search.focus();
      }
    });

    this.compose.addEventListener("send", (event) => {
      void this.send((event as CustomEvent<SendRequest>).detail);
    });

    this.contacts_list.addEventListener("pick-contact", (event) => {
      const name = (event as CustomEvent<string>).detail;
      this.filters.with = this.filters.with === name ? "" : name;
      this.contacts_list.active_name = this.filters.with;
      this.update_filters_indicator();
      this.apply_default_recipients();
      void this.load_messages();
    });

    this.contacts_list.addEventListener("mode-change", (event) => {
      this.set_contacts_mode((event as CustomEvent<ContactMode>).detail);
    });

    this.contacts_list.addEventListener("toggle-favourite", (event) => {
      void this.toggle_favourite((event as CustomEvent<string>).detail);
    });

    this.message_list.addEventListener("reply", (event) => {
      const { message } = (event as CustomEvent<{ message: ChatMessage }>).detail;
      this.compose.replyTo = message;
      this.compose.focus();
    });
    this.message_list.addEventListener("jump-to-message", (event) => {
      const id = (event as CustomEvent<number>).detail;
      void this.jump_to_message(id);
    });
    this.message_list.addEventListener("view-image", (event) => {
      const { url, alt } = (
        event as CustomEvent<{ url: string; alt: string }>
      ).detail;
      open_image(url, alt);
    });
    this.message_list.addEventListener("edit-save", (event) => {
      const { message, body } = (
        event as CustomEvent<{ message: ChatMessage; body: string }>
      ).detail;
      void this.run(
        () => edit_message(message.id, body),
        "The message was changed.",
        "Could not change the message.",
      );
    });
    this.message_list.addEventListener("delete", (event) => {
      const { message } = (event as CustomEvent<{ message: ChatMessage }>).detail;
      if (!window.confirm("Delete this message? The recipients will see that it was deleted.")) {
        return;
      }
      void this.run(
        () => delete_message(message.id),
        "The message was deleted.",
        "Could not delete the message.",
      );
    });
    this.message_list.addEventListener("toggle-reaction", (event) => {
      const { message, emoji } = (
        event as CustomEvent<{ message: ChatMessage; emoji: string }>
      ).detail;
      const call = reacted_with(message, emoji, this.self_name)
        ? () => remove_reaction(message.id, emoji)
        : () => add_reaction(message.id, emoji);
      void this.run(call, "", "Could not change the reaction.");
    });
    this.message_list.addEventListener("react", (event) => {
      const { message, emoji } = (
        event as CustomEvent<{ message: ChatMessage; emoji: string }>
      ).detail;
      void this.run(
        () => add_reaction(message.id, emoji),
        "",
        "Could not add the reaction.",
      );
    });

    this.settings.addEventListener("save-preferences", (event) => {
      const request = (event as CustomEvent<PreferencesRequest>).detail;
      void this.save_preferences(request);
    });

    // Granting the permission and saving the preference are two gestures; the first one may
    // happen before the second, so the subscription is attempted as soon as it is granted.
    this.settings.addEventListener("notification-permission-granted", () => {
      void this.enable_push();
    });

    this.load_more.addEventListener("click", () => {
      const last = this.messages[this.messages.length - 1];
      if (last !== undefined) void this.load_messages(last.id);
    });

    this.search.addEventListener("input", () => {
      if (this.search_timer !== null) window.clearTimeout(this.search_timer);
      this.search_timer = window.setTimeout(() => {
        this.search_timer = null;
        this.filters.q = this.search.value;
        this.update_filters_indicator();
        void this.load_messages();
      }, SEARCH_DEBOUNCE_MS);
    });
    this.sender_select.addEventListener("change", () => {
      this.filters.sender = this.sender_select.value;
      this.update_filters_indicator();
      void this.load_messages();
    });
    this.recipient_select.addEventListener("change", () => {
      this.filters.recipient = this.recipient_select.value;
      this.update_filters_indicator();
      void this.load_messages();
    });
    this.from_input.addEventListener("change", () => {
      this.filters.from = this.from_input.value;
      this.update_filters_indicator();
      void this.load_messages();
    });
    this.to_input.addEventListener("change", () => {
      this.filters.to = this.to_input.value;
      this.update_filters_indicator();
      void this.load_messages();
    });

    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") this.schedule_read();
    });
  }

  private async load_messages(
    before_id?: number,
    focus_unread = false,
  ): Promise<void> {
    this.show_status("Loading…", false);
    if (!focus_unread) this.cancel_opening_scroll();
    try {
      const fetched = await fetch_messages(this.filters, before_id);
      if (before_id === undefined) {
        this.messages = fetched;
      } else {
        let merged = this.messages;
        for (const message of fetched) merged = upsert_message(merged, message);
        this.messages = merged;
      }
      // A fresh query opens at the newest message, which is the bottom. An older page is
      // inserted above and the reader keeps looking at the same words.
      this.render_messages(before_id === undefined ? "bottom" : "anchor");
      this.load_more.hidden = fetched.length < HISTORY_PAGE;
      this.show_status("", false);
      if (focus_unread && before_id === undefined) {
        this.settle_opening_scroll(first_unread_id(this.messages, this.self_name));
      }
      this.schedule_read();
    } catch (error) {
      this.handle_api_error(error, "Could not load the messages.");
    }
  }

  private cancel_opening_scroll(): void {
    this.opening_scroll_cancel?.();
  }

  /**
   * Put the opening view on the oldest unread message, or at the bottom when there is none,
   * and keep it there while the list changes height after its first paint — lazy images,
   * wrapped attachments and the read receipts are all laid out after the first scroll. The
   * first wheel, touch or key press hands the position back to the reader.
   */
  private settle_opening_scroll(first_unread: number | null): void {
    this.cancel_opening_scroll();
    const list = this.message_list;
    let active = true;

    const apply = () => {
      if (!active) return;
      if (first_unread !== null) {
        const item = list.querySelector<HTMLElement>(
          `chat-message-item[data-message-id="${first_unread}"]`,
        );
        if (item !== null) {
          item.scrollIntoView({ block: "start" });
          return;
        }
      }
      list.scrollTop = list.scrollHeight;
    };
    const settle = () => {
      apply();
      window.requestAnimationFrame(apply);
    };

    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(settle);
    let timer: number | null = null;
    const cancel = () => {
      if (!active) return;
      active = false;
      observer?.disconnect();
      if (timer !== null) window.clearTimeout(timer);
      window.removeEventListener("wheel", cancel);
      window.removeEventListener("touchstart", cancel);
      window.removeEventListener("keydown", cancel);
      list.removeEventListener("pointerdown", cancel);
      list.removeEventListener("load", settle, true);
      list.removeEventListener("error", settle, true);
      this.opening_scroll_cancel = null;
    };
    this.opening_scroll_cancel = cancel;
    window.addEventListener("wheel", cancel, { passive: true });
    window.addEventListener("touchstart", cancel, { passive: true });
    window.addEventListener("keydown", cancel);
    list.addEventListener("pointerdown", cancel, { passive: true });
    list.addEventListener("load", settle, true);
    list.addEventListener("error", settle, true);
    timer = window.setTimeout(cancel, 15_000);
    if (observer !== null) {
      observer.observe(list);
      for (const item of Array.from(list.querySelectorAll("chat-message-item"))) {
        observer.observe(item);
      }
    }
    settle();
  }

  private async send(request: SendRequest): Promise<void> {
    this.compose.busy_now = true;
    try {
      const created = await send_message(
        request.body,
        request.recipients,
        request.replyToId,
      );
      this.messages = upsert_message(this.messages, created);
      this.render_messages("bottom");
      this.last_destination = [...request.recipients];
      this.last_destination_at = Date.now();
      this.compose.clear();
      this.apply_default_recipients();

      const failures: string[] = [];
      let latest = created;
      for (const file of request.files) {
        try {
          latest = await upload_attachment(created.id, file);
          this.messages = upsert_message(this.messages, latest);
          this.render_messages("bottom");
        } catch (error) {
          const reason = error instanceof Error ? error.message : String(error);
          failures.push(`${file.name}: ${reason}`);
        }
      }

      if (failures.length > 0) {
        this.show_status(
          `The message was sent, but an attachment failed — ${failures.join("; ")}`,
          true,
        );
      } else {
        this.show_status("Message sent.", false);
      }
    } catch (error) {
      this.handle_api_error(error, "Could not send the message.");
    } finally {
      this.compose.busy_now = false;
    }
  }

  /**
   * Follow a reply quote to the message it answers. The original is usually already in the
   * loaded history; when it is older than the page, or the active filter left it out, the one
   * message is fetched and placed in the list so there is something to jump to.
   */
  private async jump_to_message(id: number): Promise<void> {
    if (this.messages.some((message) => message.id === id)) {
      this.scroll_to_message(id);
      return;
    }

    try {
      const message = await fetch_message(id);
      this.messages = upsert_message(this.messages, message);
      this.render_messages("keep");
      this.scroll_to_message(id);
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) {
        this.show_status("The original message is not available.", true);
        return;
      }
      this.handle_api_error(error, "Could not open the original message.");
    }
  }

  private scroll_to_message(id: number): void {
    const item = this.message_list.querySelector<HTMLElement>(
      `chat-message-item[data-message-id="${id}"]`,
    );
    if (item === null) {
      this.show_status("The original message is not in the loaded history.", true);
      return;
    }
    item.scrollIntoView({ block: "center", behavior: "smooth" });
    // Restarting the class is what makes a second click on the same quote flash again.
    item.classList.remove("jump-target");
    void item.offsetWidth;
    item.classList.add("jump-target");
    window.setTimeout(() => item.classList.remove("jump-target"), 2600);
  }

  /** Show the result of one message action without letting two run interleaved. */
  private async run(
    action: () => Promise<ChatMessage>,
    success: string,
    failure: string,
  ): Promise<void> {
    try {
      const message = await action();
      this.messages = upsert_message(this.messages, message);
      this.render_messages();
      if (success !== "") this.show_status(success, false);
    } catch (error) {
      this.handle_api_error(error, failure);
    }
  }

  private async save_preferences(request: PreferencesRequest): Promise<void> {
    try {
      const saved = await save_preferences(
        request.method,
        request.frequency,
        request.email,
      );
      this.apply_preferences(saved);
      this.settings.close();
      this.show_status("Notification preferences saved.", false);
      if (saved.method === "web" && saved.frequency === "instant") {
        void this.enable_push();
      }
    } catch (error) {
      const message =
        error instanceof ApiError ? error.message : "Could not save the preferences.";
      this.settings.show_status(message, true);
    }
  }

  /**
   * Register this browser for Web Push. The page's own notification can only fire while the page
   * is alive; on Android the PWA is suspended or closed and only a push reaches it. Once this
   * succeeds the page stops showing its own copy, so the two deliveries cannot double up.
   */
  private async enable_push(): Promise<void> {
    if (!("serviceWorker" in navigator) || !("PushManager" in window)) return;
    if (Notification.permission !== "granted") return;
    if (this.preferences.method !== "web" || this.preferences.frequency !== "instant") {
      return;
    }
    try {
      const registration = await navigator.serviceWorker.ready;
      const public_key = await fetch_push_key();
      let subscription = await registration.pushManager.getSubscription();
      if (subscription !== null && !application_key_matches(subscription, public_key)) {
        // The deployment's VAPID key changed. A subscription signed by the old key is dead;
        // drop it here and let the next line make one for the current key.
        const old_endpoint = subscription.endpoint;
        await subscription.unsubscribe();
        void forget_push_subscription(old_endpoint).catch(() => {});
        subscription = null;
      }
      if (subscription === null) {
        subscription = await registration.pushManager.subscribe({
          userVisibleOnly: true,
          applicationServerKey: url_base64_to_bytes(public_key),
        });
      }
      const json = subscription.toJSON();
      const p256dh = json.keys?.p256dh;
      const auth = json.keys?.auth;
      if (json.endpoint === undefined || p256dh === undefined || auth === undefined) {
        return;
      }
      await save_push_subscription({
        endpoint: json.endpoint,
        keys: { p256dh, auth },
      });
      this.push_active = true;
    } catch (error) {
      log_warn("could not enable Web Push notifications", error);
    }
  }

  /**
   * Draw the history oldest first, so the newest message is at the bottom where a chat puts it.
   *
   * `this.messages` stays newest first because that is the order the server pages in and the
   * order `beforeId` walks. The scroll mode says what should happen to the reader's position:
   * a fresh page opens at the bottom, a page of older messages is inserted above without moving
   * the words in view, and a new message follows only when the reader was already at the bottom.
   */
  private render_messages(mode: "bottom" | "anchor" | "follow" | "keep" = "keep"): void {
    const list = this.message_list;
    const previous_height = list.scrollHeight;
    const previous_top = list.scrollTop;
    const was_at_bottom = previous_height - previous_top - list.clientHeight < 80;

    const existing = new Map<number, ChatMessageItem>();
    for (const child of Array.from(list.children)) {
      if (child instanceof ChatMessageItem) {
        existing.set(Number(child.dataset.messageId), child);
      }
    }

    const ordered: ChatMessageItem[] = [];
    for (const message of [...this.messages].reverse()) {
      let item = existing.get(message.id);
      if (item === undefined) {
        item = document.createElement("chat-message-item");
        item.dataset.messageId = String(message.id);
        item.selfName = this.self_name;
      }
      item.message = message;
      ordered.push(item);
    }

    if (ordered.length === 0) {
      list.replaceChildren(el("p", "chat-empty", "No messages yet."));
    } else {
      list.replaceChildren(...ordered);
    }

    if (mode === "bottom" || (mode === "follow" && was_at_bottom)) {
      list.scrollTop = list.scrollHeight;
    } else if (mode === "anchor") {
      // Older messages were added above: move the scroll by exactly the height they added, so
      // the message the reader was looking at stays where it was.
      list.scrollTop = previous_top + (list.scrollHeight - previous_height);
    } else {
      list.scrollTop = previous_top;
    }
  }

  private connect_socket(): void {
    this.socket = new ChatSocket(socket_url(), {
      on_event: (event) => this.on_socket(event),
      on_state: (connected) => this.set_connected(connected),
    });
    this.socket.connect();
  }

  private on_socket(event: ServerEvent): void {
    switch (event.type) {
      case "message": {
        const present = this.messages.some((message) => message.id === event.message.id);
        if (!matches_filters(event.message, this.filters)) {
          if (present) {
            this.messages = this.messages.filter(
              (message) => message.id !== event.message.id,
            );
            this.render_messages();
          }
          return;
        }
        this.messages = upsert_message(this.messages, event.message);
        // A new message at the bottom follows only a reader who is already there; somebody
        // reading older messages is not pulled away from them.
        this.render_messages("follow");
        if (event.message.sender.name !== this.self_name) this.schedule_read();
        return;
      }
      case "notification":
        this.show_notification(event.message);
        return;
      case "ready":
      case "pong":
        return;
    }
  }

  private set_connected(connected: boolean): void {
    this.connection_line.textContent = connected ? "Connected" : "Reconnecting…";
    this.connection_line.classList.toggle("offline", !connected);
    if (connected) {
      // A socket that was down may have missed messages; the history is the authority.
      if (this.ever_connected) void this.load_messages();
      this.ever_connected = true;
    }
  }

  private is_muted(): boolean {
    const until = this.preferences.mutedUntil;
    return until !== null && until > Date.now();
  }

  private apply_preferences(preferences: Preferences): void {
    this.preferences = preferences;
    this.settings.preferences = preferences;
    this.mute_dialog.mutedUntil = preferences.mutedUntil;
    this.update_mute_button();
    this.schedule_mute_expiry();
  }

  private update_mute_button(): void {
    const muted = this.is_muted();
    this.mute_button.classList.toggle("muted", muted);
    const label = muted
      ? `Notifications muted until ${format_muted_until(this.preferences.mutedUntil!)}`
      : "Mute notifications";
    this.mute_button.setAttribute("aria-label", label);
    this.mute_button.title = label;
  }

  private schedule_mute_expiry(): void {
    if (this.mute_timer !== null) {
      window.clearTimeout(this.mute_timer);
      this.mute_timer = null;
    }
    const until = this.preferences.mutedUntil;
    if (until === null || until <= Date.now()) return;
    // setTimeout is limited to a signed 32-bit delay; a longer mute asks again when the timer
    // fires, still muted, and the icon changes at the real expiry.
    const delay = Math.min(until - Date.now(), 2_147_483_647);
    this.mute_timer = window.setTimeout(() => {
      this.mute_timer = null;
      this.update_mute_button();
      this.mute_dialog.mutedUntil = this.preferences.mutedUntil;
      this.schedule_mute_expiry();
    }, delay);
  }

  private async mute_for(minutes: number): Promise<void> {
    this.mute_dialog.set_busy(true);
    try {
      const saved = await mute_notifications(minutes);
      this.apply_preferences(saved);
      this.mute_dialog.close();
      const until = saved.mutedUntil;
      this.show_status(
        until === null
          ? "Notifications muted."
          : `Notifications muted until ${format_muted_until(until)}.`,
        false,
      );
    } catch (error) {
      const message =
        error instanceof ApiError ? error.message : "Could not mute notifications.";
      this.mute_dialog.show_status(message, true);
    } finally {
      this.mute_dialog.set_busy(false);
    }
  }

  private async unmute_now(): Promise<void> {
    this.mute_dialog.set_busy(true);
    try {
      const saved = await unmute_notifications();
      this.apply_preferences(saved);
      this.mute_dialog.close();
      this.show_status("Notifications unmuted.", false);
    } catch (error) {
      const message =
        error instanceof ApiError ? error.message : "Could not unmute notifications.";
      this.mute_dialog.show_status(message, true);
    } finally {
      this.mute_dialog.set_busy(false);
    }
  }

  private show_notification(message: ChatMessage): void {
    if (this.is_muted()) return;
    if (this.push_active) return;
    if (this.preferences.frequency === "off") return;
    if (this.preferences.method !== "web") return;
    if (!("Notification" in window) || Notification.permission !== "granted") return;
    if (!document.hidden) return;

    const body = message.deleted
      ? "This message was deleted."
      : message.body.trim() === ""
        ? "Sent you an attachment."
        : message.body.replace(/\s+/g, " ").slice(0, 140);
    // Chrome on Android refuses `new Notification` entirely and allows only the service
    // worker's own showNotification; the page notification remains the fallback for browsers
    // where the worker is not registered (a development server, for instance).
    void (async () => {
      try {
        const registration =
          "serviceWorker" in navigator
            ? await navigator.serviceWorker.getRegistration("/chat/")
            : undefined;
        const options: NotificationOptions = {
          body,
          tag: `chat-${message.id}`,
          // The coloured chat icon. Chrome on Android does not draw the badge without a large
          // icon beside it.
          icon: NOTIFICATION_ICON,
          // Android draws this monochrome tulip in the status bar and tints it itself.
          badge: NOTIFICATION_BADGE,
        };
        if (registration !== undefined) {
          await registration.showNotification(message.sender.name, options);
          return;
        }
        const notice = new Notification(message.sender.name, options);
        notice.onclick = () => {
          window.focus();
          notice.close();
        };
      } catch (error) {
        log_warn("could not show a browser notification", error);
      }
    })();
  }

  private schedule_read(): void {
    if (document.visibilityState !== "visible") return;
    if (this.read_timer !== null) return;
    this.read_timer = window.setTimeout(() => {
      this.read_timer = null;
      this.mark_visible_read();
    }, READ_DEBOUNCE_MS);
  }

  private mark_visible_read(): void {
    if (document.visibilityState !== "visible") return;
    const unread = unread_ids(this.messages, this.self_name);
    if (unread.length === 0) return;

    const marked = mark_own_read(this.messages, this.self_name, Date.now());
    this.messages = marked.messages;
    this.render_messages();
    void mark_read(marked.ids).catch((error) => {
      log_warn("could not mark the messages read", error);
    });
  }

  private fill_selects(): void {
    const contacts =
      this.contacts_mode === "favourites"
        ? this.contacts.filter((contact) => contact.favourite)
        : this.contacts;
    for (const select of [this.sender_select, this.recipient_select]) {
      const current = select.value;
      select.replaceChildren();
      const anyone = el("option", "", "Anyone");
      anyone.value = "";
      select.append(anyone);
      for (const contact of contacts) {
        const option = el("option", "", contact.name);
        option.value = contact.name;
        select.append(option);
      }
      // A value the shorter list no longer offers is not a filter that can still be shown.
      select.value = contacts.some((contact) => contact.name === current) ? current : "";
    }
    this.filters.sender = this.sender_select.value;
    this.filters.recipient = this.recipient_select.value;
  }

  /**
   * What a fresh compose box starts with: the person whose conversation is open, or the last
   * destination while it is less than five minutes old. A reader can always change it; the
   * default only fills an empty box.
   */
  private apply_default_recipients(): void {
    this.compose.defaultRecipients = default_recipients(
      this.filters.with,
      this.last_destination,
      this.last_destination_at,
      Date.now(),
    );
  }

  private set_contacts_mode(mode: ContactMode): void {
    this.contacts_mode = mode;
    this.contacts_list.contact_mode = mode;
    this.compose.favouritesOnly = mode === "favourites";
    this.refresh_contact_filters();
  }

  private async toggle_favourite(name: string): Promise<void> {
    const contact = this.contacts.find((candidate) => candidate.name === name);
    if (contact === undefined) return;
    const wanted = !contact.favourite;
    // The lists change at once; a refused request puts the star and the lists back.
    contact.favourite = wanted;
    this.refresh_contacts();
    try {
      await set_favourite(name, wanted);
    } catch (error) {
      contact.favourite = !wanted;
      this.refresh_contacts();
      this.show_status("Could not save the favourite.", true);
      log_warn("could not save a favourite", error);
    }
  }

  /**
   * Redraw every list that shows contacts after one became or stopped being a favourite. When
   * the last favourite is removed while the short list is showing, fall back to All: there is
   * nothing left for Favourites to show.
   */
  private refresh_contacts(): void {
    if (
      this.contacts_mode === "favourites" &&
      !this.contacts.some((contact) => contact.favourite)
    ) {
      this.contacts_mode = "all";
      this.contacts_list.contact_mode = "all";
      this.compose.favouritesOnly = false;
    }
    this.contacts_list.contacts_now = this.contacts;
    this.compose.contacts = this.contacts;
    this.refresh_contact_filters();
  }

  /** Rebuild the filters after the visible contact list changed, reloading if one disappeared. */
  private refresh_contact_filters(): void {
    const previous = `${this.filters.sender}\n${this.filters.recipient}`;
    this.fill_selects();
    if (`${this.filters.sender}\n${this.filters.recipient}` !== previous) {
      void this.load_messages();
    }
  }

  private clear_filters(): void {
    this.filters = empty_filters();
    this.search.value = "";
    this.sender_select.value = "";
    this.recipient_select.value = "";
    this.from_input.value = "";
    this.to_input.value = "";
    this.contacts_list.active_name = "";
    this.update_filters_indicator();
    void this.load_messages();
  }

  /** A hidden filter must not be a forgotten one: the search icon says one is in force. */
  private update_filters_indicator(): void {
    const active = filter_is_active(this.filters);
    this.filters_button.classList.toggle("active", active);
    this.filters_button.setAttribute(
      "aria-label",
      active ? "Search and filters (active)" : "Search and filters",
    );
  }

  private show_status(text: string, error: boolean): void {
    this.status_line.textContent = text;
    this.status_line.classList.toggle("error", error);
  }

  private handle_api_error(error: unknown, fallback: string): void {
    if (error instanceof ApiError && error.status === 401) {
      go_to_login();
      return;
    }
    if (error instanceof ApiError && error.status === 403) {
      this.show_status(
        error.message || "You do not have the chat role.",
        true,
      );
      return;
    }
    const message = error instanceof Error ? error.message : fallback;
    this.show_status(message, true);
  }

  private handle_start_error(error: unknown): void {
    if (error instanceof ApiError && error.status === 401) {
      go_to_login();
      return;
    }
    if (error instanceof ApiError && error.status === 403) {
      show_boot_error(
        this.root,
        error.message || "Your account does not have the chat role.",
      );
      return;
    }
    const message =
      error instanceof Error ? error.message : "Could not reach the chat service.";
    show_boot_error(this.root, message);
  }
}

/** A bell, with a slash drawn over it while notifications are muted. */
function mute_icon(): SVGSVGElement {
  const namespace = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(namespace, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("focusable", "false");
  svg.classList.add("header-icon");
  const outline = (d: string, className = ""): SVGPathElement => {
    const path = document.createElementNS(namespace, "path");
    path.setAttribute("d", d);
    path.setAttribute("fill", "none");
    path.setAttribute("stroke", "currentColor");
    path.setAttribute("stroke-width", "2");
    path.setAttribute("stroke-linecap", "round");
    path.setAttribute("stroke-linejoin", "round");
    if (className !== "") path.classList.add(className);
    return path;
  };
  svg.append(
    outline("M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"),
    outline("M13.73 21a2 2 0 0 1-3.46 0"),
    outline("M3 3l18 18", "mute-slash"),
  );
  return svg;
}

function labelled(text: string, control: HTMLElement): HTMLElement {
  const label = el("label", "filter");
  label.append(el("span", "filter-label", text), control);
  return label;
}

/** The base64url VAPID key in the byte shape `pushManager.subscribe` expects. */
function url_base64_to_bytes(value: string): Uint8Array<ArrayBuffer> {
  const padding = "=".repeat((4 - (value.length % 4)) % 4);
  const normalised = (value + padding).replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(normalised);
  const bytes = new Uint8Array(new ArrayBuffer(raw.length));
  for (let index = 0; index < raw.length; index += 1) {
    bytes[index] = raw.charCodeAt(index);
  }
  return bytes;
}

/** Whether an existing subscription was made for the key this deployment signs with. */
function application_key_matches(
  subscription: PushSubscription,
  public_key: string,
): boolean {
  const current = subscription.options.applicationServerKey;
  if (current === null) return false;
  const expected = url_base64_to_bytes(public_key);
  const actual = new Uint8Array(current);
  return (
    actual.length === expected.length &&
    actual.every((byte, index) => byte === expected[index])
  );
}

function show_boot_error(root: HTMLElement, message: string): void {
  const panel = el("div", "boot-error");
  panel.setAttribute("role", "alert");
  const retry = button("Try again", "button primary");
  retry.addEventListener("click", () => void start(root));
  panel.append(
    el("h1", "", "The chat did not start"),
    el("p", "", message),
    retry,
  );
  root.replaceChildren(panel);
}
