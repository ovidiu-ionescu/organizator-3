/**
 * The menu behind the three dots, the same destinations every app on this host offers.
 *
 * Chat is a page of its own; the entries leave the document rather than going through a router.
 * The menu does not list Chat itself, for the same reason the memo menu does not list Memos.
 */
import { button, el } from "./dom";
import { log_warn } from "./log";

interface MenuEntry {
  label: string;
  icon?: string;
  run: () => void;
}

const go = (where: string): void => {
  window.location.assign(where);
};

async function log_out(): Promise<void> {
  try {
    const response = await fetch("/organizator/logout", {
      credentials: "include",
      method: "GET",
    });
    if (!response.ok) {
      log_warn("signing out was refused", { status: response.status });
    }
  } catch (error) {
    log_warn("could not reach the server to sign out", error);
  }
  window.location.assign("/login.html");
}

const entries = (): MenuEntry[] => [
  {
    label: "Memos",
    icon: "/images/ic_insert_comment_48px.svg",
    run: () => go("/memo/"),
  },
  {
    label: "Calendar",
    icon: "/images/ic_today_48px.svg",
    run: () => go("/calendar"),
  },
  {
    label: "Videocall",
    icon: "/images/ic_videocam_48px.svg",
    run: () => go("/videocall/"),
  },
  {
    label: "User administration",
    icon: "/images/ic_people_48px.svg",
    run: () => go("/user-admin/"),
  },
  {
    label: "Memo Maintenance",
    run: () => go("/memo/$$$admin"),
  },
  { label: "Journal", run: () => go("/journal") },
  { label: "Log out", run: () => void log_out() },
];

export function open_app_menu(): void {
  const dialog = el("dialog", "app-menu-dialog");
  dialog.setAttribute("aria-label", "Application menu");

  const form = el("form", "app-menu-form");
  form.method = "dialog";

  for (const entry of entries()) {
    const item = button("", "menu-entry");
    if (entry.icon !== undefined) {
      const icon = el("img", "menu-icon");
      icon.src = entry.icon;
      icon.alt = "";
      item.append(icon);
    }
    item.append(document.createTextNode(entry.label));
    item.addEventListener("click", () => {
      dialog.close();
      entry.run();
    });
    form.append(item);
  }

  const close = button("Close", "button app-menu-close");
  close.addEventListener("click", () => dialog.close());
  form.append(close);

  dialog.append(form);
  dialog.addEventListener("close", () => dialog.remove());
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
  document.body.append(dialog);

  if (typeof dialog.showModal === "function") {
    dialog.showModal();
  } else {
    dialog.setAttribute("open", "");
  }
  form.querySelector<HTMLButtonElement>(".menu-entry")?.focus();
}
