import { button, el } from "../dom";

export interface MuteRequest {
  minutes: number;
}

const DURATIONS: [number, string][] = [
  [60, "1 hour"],
  [240, "4 hours"],
  [480, "8 hours"],
  [1440, "24 hours"],
  [4320, "3 days"],
  [10080, "7 days"],
];

/// A date and time the reader can read in the notification status and the mute dialog.
export function format_muted_until(epoch_ms: number): string {
  return new Date(epoch_ms).toLocaleString([], {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

/**
 * The mute control: one hour by default, longer durations when wanted, and an unmute button once
 * a mute is active. It does not call the API; the page applies the answer and sets `mutedUntil`.
 */
export class MuteDialog extends HTMLElement {
  private readonly dialog: HTMLDialogElement;
  private readonly state: HTMLElement;
  private readonly duration_caption: HTMLElement;
  private readonly duration: HTMLSelectElement;
  private readonly unmute: HTMLButtonElement;
  private readonly submit: HTMLButtonElement;
  private readonly status: HTMLElement;
  private muted_until: number | null = null;

  constructor() {
    super();

    this.dialog = el("dialog", "settings-dialog mute-dialog");
    this.dialog.setAttribute("aria-labelledby", "mute-title");
    const form = el("form", "settings-form");

    const title = el("h2", "settings-title", "Mute notifications");
    title.id = "mute-title";
    form.append(title);

    this.state = el("p", "mute-state");
    form.append(this.state);

    const duration_label = el("label", "settings-row");
    this.duration_caption = el("span", "", "Mute for");
    this.duration = el("select", "field");
    for (const [minutes, text] of DURATIONS) {
      const option = el("option", "", text);
      option.value = String(minutes);
      this.duration.append(option);
    }
    duration_label.append(this.duration_caption, this.duration);
    form.append(duration_label);

    this.status = el("p", "settings-status");
    this.status.setAttribute("role", "status");
    this.status.setAttribute("aria-live", "polite");
    form.append(this.status);

    const actions = el("div", "settings-actions");
    this.unmute = button("Unmute", "button");
    this.submit = button("Mute", "button primary", "submit");
    const close = button("Close", "button");
    actions.append(this.unmute, close, this.submit);
    form.append(actions);

    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const minutes = Number(this.duration.value);
      this.dispatchEvent(
        new CustomEvent<MuteRequest>("mute-notifications", {
          detail: { minutes },
          bubbles: true,
          composed: true,
        }),
      );
    });
    this.unmute.addEventListener("click", () => {
      this.dispatchEvent(
        new CustomEvent("unmute-notifications", { bubbles: true, composed: true }),
      );
    });
    close.addEventListener("click", () => this.close());

    this.dialog.append(form);
  }

  connectedCallback(): void {
    this.classList.add("settings-panel");
    if (this.dialog.parentElement !== this) this.append(this.dialog);
  }

  set mutedUntil(value: number | null) {
    this.muted_until = value;
    this.render_state();
  }

  get muted(): boolean {
    return this.muted_until !== null && this.muted_until > Date.now();
  }

  open(): void {
    this.duration.value = "60";
    this.show_status("", false);
    this.set_busy(false);
    this.render_state();
    if (typeof this.dialog.showModal === "function") {
      this.dialog.showModal();
    } else {
      this.dialog.setAttribute("open", "");
    }
    this.duration.focus();
  }

  close(): void {
    if (typeof this.dialog.close === "function") {
      this.dialog.close();
    } else {
      this.dialog.removeAttribute("open");
    }
  }

  set_busy(value: boolean): void {
    this.submit.disabled = value;
    this.unmute.disabled = value;
  }

  show_status(text: string, error: boolean): void {
    this.status.textContent = text;
    this.status.classList.toggle("error", error);
  }

  private render_state(): void {
    const muted = this.muted;
    this.state.textContent = muted
      ? `Notifications are muted until ${format_muted_until(this.muted_until!)}.`
      : "Notifications are on.";
    this.duration_caption.textContent = muted ? "Extend mute by" : "Mute for";
    this.submit.textContent = muted ? "Extend mute" : "Mute";
    this.unmute.hidden = !muted;
  }
}

if (!customElements.get("chat-mute")) {
  customElements.define("chat-mute", MuteDialog);
}
