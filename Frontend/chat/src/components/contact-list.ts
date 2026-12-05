import { button, el } from "../dom";
import type { Contact } from "../types";

/** The two versions of the contact list: the short one and everyone. */
export type ContactMode = "favourites" | "all";

const MODES: ContactMode[] = ["favourites", "all"];

/**
 * The people the chat can be addressed to: everyone with the `chat` role except the reader.
 * Choosing one filters the history to messages between the two; choosing "Everyone" clears
 * that filter. The list has two versions — favourites and everyone — and the star on a person
 * asks the page to move them between the two. The component only says what was chosen.
 */
export class ChatContacts extends HTMLElement {
  private contacts: Contact[] = [];
  private active = "";
  private mode: ContactMode = "all";
  private readonly heading: HTMLElement;
  private readonly modes: HTMLElement;
  private readonly list: HTMLUListElement;

  // The constructor only creates the pieces. Attaching them is the connected callback's job: a
  // custom element constructor that adds attributes or children is refused with NotSupportedError.
  constructor() {
    super();
    this.heading = el("h2", "contacts-heading", "Contacts");
    this.modes = el("div", "contact-modes");
    this.list = el("ul", "contacts-list");
  }

  connectedCallback(): void {
    this.classList.add("chat-contacts");
    if (this.list.parentElement !== this) {
      this.append(this.heading, this.modes, this.list);
    }
  }

  set contacts_now(value: Contact[]) {
    this.contacts = value;
    this.render();
  }

  set active_name(value: string) {
    this.active = value;
    this.render();
  }

  set contact_mode(value: ContactMode) {
    this.mode = value;
    this.render();
  }

  private visible_contacts(): Contact[] {
    return this.mode === "favourites"
      ? this.contacts.filter((contact) => contact.favourite)
      : this.contacts;
  }

  private render_modes(): void {
    if (this.modes.childElementCount === 0) {
      for (const mode of MODES) {
        const choice = button(
          mode === "favourites" ? "Favourites" : "All",
          "contact-mode",
        );
        choice.addEventListener("click", () => {
          if (this.mode === mode) return;
          this.mode = mode;
          this.render();
          this.dispatchEvent(
            new CustomEvent<ContactMode>("mode-change", {
              detail: mode,
              bubbles: true,
              composed: true,
            }),
          );
        });
        this.modes.append(choice);
      }
    }
    // Update in place so a keyboard focus stays on the tab that was just used.
    const choices = this.modes.querySelectorAll<HTMLButtonElement>(".contact-mode");
    choices.forEach((choice, index) => {
      const active = this.mode === MODES[index];
      choice.setAttribute("aria-pressed", String(active));
      choice.classList.toggle("active", active);
    });
  }

  private render(): void {
    this.render_modes();
    this.list.replaceChildren();

    const everyone = el("li", "contact-row");
    const all = button("Everyone", "contact");
    all.setAttribute("aria-pressed", this.active === "" ? "true" : "false");
    all.classList.toggle("active", this.active === "");
    all.addEventListener("click", () =>
      this.dispatchEvent(
        new CustomEvent<string>("pick-contact", {
          detail: "",
          bubbles: true,
          composed: true,
        }),
      ),
    );
    everyone.append(all);
    this.list.append(everyone);

    const visible = this.visible_contacts();
    for (const contact of visible) {
      const item = el("li", "contact-row");
      const choice = button(contact.name, "contact");
      const active = this.active === contact.name;
      choice.setAttribute("aria-pressed", active ? "true" : "false");
      choice.classList.toggle("active", active);
      choice.addEventListener("click", () =>
        this.dispatchEvent(
          new CustomEvent<string>("pick-contact", {
            detail: contact.name,
            bubbles: true,
            composed: true,
          }),
        ),
      );

      const star = button(contact.favourite ? "★" : "☆", "contact-star");
      const label = contact.favourite
        ? `Remove ${contact.name} from favourites`
        : `Add ${contact.name} to favourites`;
      star.setAttribute("aria-label", label);
      star.setAttribute("aria-pressed", String(contact.favourite));
      star.title = label;
      star.addEventListener("click", () =>
        this.dispatchEvent(
          new CustomEvent<string>("toggle-favourite", {
            detail: contact.name,
            bubbles: true,
            composed: true,
          }),
        ),
      );

      item.append(choice, star);
      this.list.append(item);
    }

    if (visible.length === 0) {
      this.list.append(
        el(
          "li",
          "contacts-empty",
          this.mode === "favourites"
            ? "No favourites yet. Choose All and star the people you write to most."
            : "No one else has the chat role yet.",
        ),
      );
    }
  }
}

if (!customElements.get("chat-contacts")) {
  customElements.define("chat-contacts", ChatContacts);
}
