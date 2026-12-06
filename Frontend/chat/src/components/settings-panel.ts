import { button, el } from "../dom";
import { NOTIFICATION_BADGE, NOTIFICATION_ICON } from "../notification-assets";
import type { NotificationFrequency, NotificationMethod, Preferences } from "../types";

export interface PreferencesRequest {
  method: NotificationMethod;
  frequency: NotificationFrequency;
  email: string | null;
}

/**
 * The reader's notification preferences. Browser notifications are the one delivery this page
 * can ask for itself; email is the service's, using the address saved here. The browser only
 * grants the permission from a user gesture, which is why it has its own button.
 */
export class SettingsPanel extends HTMLElement {
  private readonly dialog: HTMLDialogElement;
  private readonly method: HTMLSelectElement;
  private readonly frequency: HTMLSelectElement;
  private readonly email: HTMLInputElement;
  private readonly permission: HTMLButtonElement;
  private readonly test_notification: HTMLButtonElement;
  private readonly status: HTMLElement;

  constructor() {
    super();

    this.dialog = el("dialog", "settings-dialog");
    this.dialog.setAttribute("aria-labelledby", "settings-title");
    const form = el("form", "settings-form");

    form.append(el("h2", "settings-title", "Notifications"));
    form.lastElementChild?.setAttribute("id", "settings-title");

    const method_label = el("label", "settings-row", "Notify me by");
    this.method = el("select", "field");
    for (const [value, text] of [
      ["web", "Browser notification"],
      ["email", "Email"],
      ["none", "Nothing"],
    ] as const) {
      const option = el("option", "", text);
      option.value = value;
      this.method.append(option);
    }
    method_label.append(this.method);
    form.append(method_label);

    const frequency_label = el("label", "settings-row", "When");
    this.frequency = el("select", "field");
    for (const [value, text] of [
      ["instant", "As soon as a message arrives"],
      ["off", "Do not notify me"],
    ] as const) {
      const option = el("option", "", text);
      option.value = value;
      this.frequency.append(option);
    }
    frequency_label.append(this.frequency);
    form.append(frequency_label);

    const email_label = el("label", "settings-row", "Email address");
    this.email = el("input", "field");
    this.email.type = "email";
    this.email.autocomplete = "email";
    this.email.placeholder = "you@example.org";
    email_label.append(this.email);
    form.append(email_label);

    this.permission = button("Allow browser notifications", "button");
    form.append(this.permission);

    // Shows the two images without waiting for somebody else to send a message: a notification
    // that looks wrong is then a browser/asset question, not a push delivery one.
    this.test_notification = button("Send a test notification", "button");
    this.test_notification.disabled = true;
    form.append(this.test_notification);

    this.status = el("p", "settings-status");
    this.status.setAttribute("role", "status");
    this.status.setAttribute("aria-live", "polite");
    form.append(this.status);

    const actions = el("div", "settings-actions");
    const save = button("Save", "button primary", "submit");
    const cancel = button("Cancel", "button");
    actions.append(save, cancel);
    form.append(actions);

    form.addEventListener("submit", (event) => {
      event.preventDefault();
      this.save();
    });
    cancel.addEventListener("click", () => this.close());
    this.method.addEventListener("change", () => {
      this.update_email_state();
      this.update_permission_state();
    });
    this.permission.addEventListener("click", () => void this.ask_permission());
    this.test_notification.addEventListener("click", () =>
      void this.send_test_notification(),
    );

    this.dialog.append(form);
  }

  // A custom element constructor may not add attributes or children; the dialog and the class
  // are attached once the element is in the document.
  connectedCallback(): void {
    this.classList.add("settings-panel");
    if (this.dialog.parentElement !== this) this.append(this.dialog);
  }

  set preferences(value: Preferences) {
    this.method.value = value.method;
    this.frequency.value = value.frequency;
    this.email.value = value.email ?? "";
    this.update_email_state();
  }

  open(): void {
    this.status.textContent = "";
    this.update_permission_state();
    if (typeof this.dialog.showModal === "function") {
      this.dialog.showModal();
    } else {
      this.dialog.setAttribute("open", "");
    }
    this.method.focus();
  }

  close(): void {
    if (typeof this.dialog.close === "function") {
      this.dialog.close();
    } else {
      this.dialog.removeAttribute("open");
    }
  }

  show_status(text: string, error: boolean): void {
    this.status.textContent = text;
    this.status.classList.toggle("error", error);
  }

  private save(): void {
    const method = this.method.value as NotificationMethod;
    const frequency = this.frequency.value as NotificationFrequency;
    const email = this.email.value.trim();
    if (method === "email" && !email.includes("@")) {
      this.show_status("Enter an email address for email notifications.", true);
      return;
    }
    this.dispatchEvent(
      new CustomEvent<PreferencesRequest>("save-preferences", {
        detail: { method, frequency, email: email === "" ? null : email },
        bubbles: true,
        composed: true,
      }),
    );
  }

  private update_email_state(): void {
    this.email.disabled = this.method.value !== "email";
    this.permission.disabled =
      this.method.value !== "web" || !("Notification" in window);
    if (!("Notification" in window)) {
      this.permission.textContent = "This browser has no notifications";
    }
  }

  private update_permission_state(): void {
    if (!("Notification" in window)) return;
    if (Notification.permission === "granted") {
      this.permission.textContent = "Browser notifications are allowed";
      this.permission.disabled = true;
      this.test_notification.disabled = false;
      return;
    }
    this.test_notification.disabled = true;
    if (Notification.permission === "denied") {
      // requestPermission() answers "denied" without a prompt now; only site settings can undo it.
      this.permission.textContent = "Notifications are blocked in the browser settings";
      this.permission.disabled = true;
      return;
    }
    this.permission.textContent = "Allow browser notifications";
    this.permission.disabled = this.method.value !== "web";
  }

  private async send_test_notification(): Promise<void> {
    if (!("Notification" in window) || Notification.permission !== "granted") {
      this.show_status("Allow browser notifications first.", true);
      return;
    }
    try {
      const registration = await navigator.serviceWorker.ready;
      await registration.showNotification("Organizator Chat", {
        body: "Notifications are working.",
        tag: "chat-test",
        icon: NOTIFICATION_ICON,
        badge: NOTIFICATION_BADGE,
      });
      this.show_status("Test notification sent.", false);
    } catch {
      this.show_status("The browser refused the test notification.", true);
    }
  }

  private async ask_permission(): Promise<void> {
    if (!("Notification" in window)) return;
    const permission = await Notification.requestPermission();
    this.show_status(
      permission === "granted"
        ? "Browser notifications are allowed."
        : "Browser notifications were not allowed.",
      permission !== "granted",
    );
    this.update_permission_state();
    if (permission === "granted") {
      this.dispatchEvent(
        new CustomEvent("notification-permission-granted", {
          bubbles: true,
          composed: true,
        }),
      );
    }
  }
}

if (!customElements.get("chat-settings")) {
  customElements.define("chat-settings", SettingsPanel);
}
