import { button, el } from "../dom";
import type { Contact } from "../types";

/**
 * The people the chat can be addressed to: everyone with the `chat` role except the reader.
 * Choosing one filters the history to messages between the two; choosing "Everyone" clears
 * that filter. The component only says what was chosen.
 */
export class ChatContacts extends HTMLElement {
  private contacts: Contact[] = [];
  private active = "";
  private readonly heading: HTMLElement;
  private readonly list: HTMLUListElement;

  // The constructor only creates the pieces. Attaching them is the connected callback's job: a
  // custom element constructor that adds attributes or children is refused with NotSupportedError.
  constructor() {
    super();
    this.heading = el("h2", "contacts-heading", "Contacts");
    this.list = el("ul", "contacts-list");
  }

  connectedCallback(): void {
    this.classList.add("chat-contacts");
    if (this.list.parentElement !== this) this.append(this.heading, this.list);
  }

  set contacts_now(value: Contact[]) {
    this.contacts = value;
    this.render();
  }

  set active_name(value: string) {
    this.active = value;
    this.render();
  }

  private render(): void {
    this.list.replaceChildren();

    const everyone = el("li");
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

    for (const contact of this.contacts) {
      const item = el("li");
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
      item.append(choice);
      this.list.append(item);
    }

    if (this.contacts.length === 0) {
      this.list.append(el("li", "contacts-empty", "No one else has the chat role yet."));
    }
  }
}

if (!customElements.get("chat-contacts")) {
  customElements.define("chat-contacts", ChatContacts);
}
