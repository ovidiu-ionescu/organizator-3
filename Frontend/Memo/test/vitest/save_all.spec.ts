import {describe, it, expect, beforeAll, afterEach, vi} from "vitest";
import * as db from "@dom/memo_db.js";
import * as server_comm from "@dom/server_comm.js";
import {raspandac} from "@dom/events.js";
import "@dom/memo-editor.js";
import type {MemoEditor} from "@dom/memo-editor.js";
import type {CacheMemo} from "@dom/memo_interfaces.js";

// New memos, so save_all goes straight to the server for each one: an existing memo is read back
// first, which is a path of its own.
//
// These assertions are written to survive other spec files sharing the same IndexedDB — the
// browser test runner gives every file the same origin — so they say "this memo was attempted
// after that one" rather than "exactly two memos were attempted".
const seed = async (id: number, text: string) => {
  const transaction = await db.get_memo_write_transaction();
  await db.raw_write_memo(transaction, { id, local: { id, text } } as CacheMemo);
};

const reply_for = (id: number) =>
  new Response(
    JSON.stringify({
      memo: { id, title: "saved", memotext: "body", savetime: 1, user: { id: 1, name: "alice" } },
      requester: { id: 1, name: "alice" },
    }),
    { headers: { "Content-Type": "application/json" } }
  );

const record_report = (): { reports: string[]; statuses: string[]; stop: () => void } => {
  const reports: string[] = [];
  const statuses: string[] = [];
  const report_listener = (event: Event) => reports.push((event as CustomEvent<string>).detail);
  const status_listener = (event: Event) => statuses.push((event as CustomEvent<string>).detail);
  raspandac.on("saveAllReport", report_listener as (event: CustomEvent<string>) => void);
  raspandac.on("saveAllStatus", status_listener as (event: CustomEvent<string>) => void);
  return {
    reports,
    statuses,
    stop: () => {
      raspandac.removeEventListener("saveAllReport", report_listener);
      raspandac.removeEventListener("saveAllStatus", status_listener);
    },
  };
};

// Which of the two memos a request is for, by what it carries in its body.
const which = (init?: RequestInit): string => {
  const body = String(init?.body ?? "");
  if (body.includes(encodeURIComponent("this one is refused"))) return "refused";
  if (body.includes(encodeURIComponent("this one is fine"))) return "fine";
  return "other";
};

describe("Saving everything that is dirty", () => {
  let attempts: string[] = [];

  beforeAll(async () => {
    await new Promise<void>((resolve) => {
      const request = window.indexedDB.deleteDatabase(db.DBName);
      request.onsuccess = () => resolve();
      request.onerror = () => resolve();
      request.onblocked = () => resolve();
    });
  });

  afterEach(() => {
    attempts = [];
    vi.unstubAllGlobals();
  });

  it("should keep going when one memo will not save", async () => {
    // Keys come out in ascending order, so the refused memo has to be the lower id for it to be
    // the one that comes first — otherwise this proves nothing about continuing past a failure.
    await seed(-112, "this one is refused");
    await seed(-111, "this one is fine");

    vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
      attempts.push(which(init));
      return which(init) === "refused"
        ? new Response("no", { status: 403 })
        : reply_for(500);
    });

    const { reports, statuses, stop } = record_report();
    await server_comm.save_all();
    stop();

    // Both were attempted, the refused one first — so the run did not stop at the failure.
    expect(attempts).to.include("refused");
    expect(attempts).to.include("fine");
    expect(attempts.indexOf("fine")).to.be.greaterThan(attempts.indexOf("refused"));

    expect(reports).to.have.lengthOf(1);
    expect(reports[0]).to.contain("did not");
    expect(reports[0]).to.contain("memo -112");
    expect(reports[0]).to.contain("403");

    // Orange, not red: the memo is still on this device, so "not synced yet" is where it stays.
    expect(statuses).to.deep.equal(["orange"]);
  });

  it("should say nothing when there is nothing waiting to be saved", async () => {
    // A memo whose local write failed leaves the button red and is in no database at all, so it
    // is not one of the unsaved memos. A run that finds nothing to send must not repaint over
    // that with a claim that everything reached the server.
    await db.drop_database();
    expect(await db.unsaved_memos()).to.be.empty;

    const { statuses, stop } = record_report();
    await server_comm.save_all();
    stop();

    expect(statuses).to.deep.equal([]);
  });

  it("should say a memo was not saved because the server already has it", async () => {
    await seed(-113, "this one the server already has");

    // What memo_write answers when a write would change nothing at all (SQLSTATE 2F006).
    vi.stubGlobal("fetch", async () => new Response("no", { status: 409 }));

    const { reports, stop } = record_report();
    await server_comm.save_all();
    stop();

    // Not "the save failed" — there was nothing to save, and saying otherwise sends the reader
    // looking for a problem that is not there.
    expect(reports).to.have.lengthOf(1);
    expect(reports[0]).to.contain("memo -113");
    expect(reports[0]).to.contain("identical to the one on the server");

    // And the record is in step now: the server said it has exactly this memo, so saying
    // otherwise for ever — re-sending it on every save — is what the refusal is there to stop.
    expect((await db.read_memo(-113))?.dirty).to.be.false;
    expect((await db.unsaved_memos()).map((m) => m.id)).not.to.include(-113);
  });

  it("should turn the button red only when the local database refused the memo", async () => {
    await seed(-121, "this one is fine");

    // A reply with no id: the save reaches the local database and fails there, which is the one
    // case the button is red for. The server always sends an id, so this is forced deliberately.
    vi.stubGlobal("fetch", async () => {
      attempts.push("reply without an id");
      return new Response(
        JSON.stringify({ memo: { title: "t", memotext: "b", user: { id: 1, name: "alice" } },
                         requester: { id: 1, name: "alice" } }),
        { headers: { "Content-Type": "application/json" } }
      );
    });

    const { reports, statuses, stop } = record_report();
    await server_comm.save_all();
    stop();

    expect(statuses).to.deep.equal(["orange", "red"]);
    expect(reports).to.have.lengthOf(1);
    expect(reports[0]).to.contain("memo -121");
  });

  it("should stop once the session is gone, and say so", async () => {
    await seed(-201, "this one is refused");
    await seed(-202, "this one is fine");

    vi.stubGlobal("fetch", async () => {
      attempts.push(which());
      return new Response("no", { status: 401 });
    });

    const { reports, statuses, stop } = record_report();
    await server_comm.save_all();
    stop();

    // Nothing can save without a session: the first attempt ends the run rather than asking the
    // rest and collecting the same answer.
    expect(attempts).to.have.lengthOf(1);
    expect(reports).to.have.lengthOf(1);
    expect(reports[0]).to.contain("not attempted, the session had expired");
    // Still orange: a session that expired says nothing about what is on this device.
    expect(statuses).to.deep.equal(["orange"]);
  });

  it("should say nothing when everything saved", async () => {
    await seed(-301, "this one is fine");

    vi.stubGlobal("fetch", async () => reply_for(600));

    const { reports, statuses, stop } = record_report();
    await server_comm.save_all();
    stop();

    expect(reports).to.deep.equal([]);
    // Green: everything reached the server.
    expect(statuses).to.deep.equal(["orange", "green"]);
  });

  it("should keep editing when the server copy is merged into the open memo", async () => {
    await db.drop_database();
    const id = 7007;
    const base_text = "# Original\nbody";
    const local_text = "# Original\nbody\nlocal addition";
    const remote_text = "# Server heading\n# Original\nbody";
    const merged_text = "# Server heading\n# Original\nbody\nlocal addition";
    const requester = { id: 1, name: "alice" };

    const transaction = await db.get_memo_write_transaction();
    await db.raw_write_memo(transaction, {
      id,
      local: { id, text: local_text, timestamp: 200, user: requester },
      server: { id, text: base_text, timestamp: 100, user: requester },
    } as CacheMemo);

    const reply = (text: string, savetime: number) => {
      const [title, ...rest] = text.split("\n");
      return new Response(
        JSON.stringify({
          memo: {
            id,
            title,
            memotext: "\n" + rest.join("\n"),
            savetime,
            user: requester,
            access_level: 3,
          },
          requester,
        }),
        { headers: { "Content-Type": "application/json" } }
      );
    };

    let saved_text = "";
    const real_fetch = globalThis.fetch;
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      const target = String(url);
      const method = init?.method ?? "GET";
      if (target.includes("memogroup")) {
        return new Response(JSON.stringify({ memogroups: [], requester }), {
          headers: { "Content-Type": "application/json" },
        });
      }
      if (target.endsWith(".svg")) {
        return new Response("<svg></svg>", {
          headers: { "Content-Type": "image/svg+xml" },
        });
      }
      if (target.includes(`/organizator/memo/${id}`) && method === "GET") {
        return reply(remote_text, 300);
      }
      if (target.endsWith("/organizator/memo/") && method === "POST") {
        saved_text = new URLSearchParams(String(init?.body ?? "")).get("text") ?? "";
        return reply(saved_text, 400);
      }
      return real_fetch(url, init);
    });

    const editor = document.createElement("memo-editor") as MemoEditor;
    editor.id = "editor";
    document.body.appendChild(editor);
    try {
      await editor.set_memo({ id, text: local_text, timestamp: 200, user: requester }, true);
      (editor.shadowRoot?.querySelector("#edit_button") as HTMLElement).click();
      expect(editor.shadowRoot?.querySelector<HTMLElement>("#editing")?.style.display).to.equal("");

      await server_comm.save_all();

      expect(saved_text).to.equal(merged_text);
      expect(
        (editor.shadowRoot?.querySelector("#source") as HTMLTextAreaElement).value
      ).to.equal(merged_text);
      // The reader was editing and stays editing: only the text was merged in.
      expect(editor.shadowRoot?.querySelector<HTMLElement>("#editing")?.style.display).to.equal("");
      expect(
        editor.shadowRoot?.querySelector<HTMLElement>("#presentation")?.style.display
      ).to.equal("none");
    } finally {
      editor.remove();
      vi.unstubAllGlobals();
    }
  });
});

describe("Deleting a memo with files attached", () => {
  const calls: Array<{url: string; method: string; body: string}> = [];

  const serve_empty_memo_with_a_file = (id: number) => {
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      const target = String(url);
      const method = init?.method ?? "GET";
      calls.push({url: target, method, body: String(init?.body ?? "")});
      if (target.includes(`/organizator/memo/${id}/files`)) {
        return new Response(
          JSON.stringify({
            files: [{id: "11111111-1111-4111-8111-111111111111", filename: "photo.png"}],
            requester: {id: 1, name: "alice"},
          }),
          {headers: {"Content-Type": "application/json"}}
        );
      }
      if (method === "DELETE") {
        return new Response(null, {status: 204});
      }
      if (target.includes(`/organizator/memo/${id}`)) {
        return new Response(
          JSON.stringify({
            memo: {id, title: "a memo", memotext: "", savetime: 100, user: {id: 1, name: "alice"}, access_level: 3},
            requester: {id: 1, name: "alice"},
          }),
          {headers: {"Content-Type": "application/json"}}
        );
      }
      return new Response("no", {status: 404});
    });
  };

  afterEach(() => {
    calls.length = 0;
    vi.unstubAllGlobals();
    document.querySelectorAll("dialog").forEach((dialog) => dialog.remove());
  });

  it("should ask about the files and delete them when told to", async () => {
    await db.drop_database();
    await seed(500, "");
    serve_empty_memo_with_a_file(500);

    const saving = server_comm.save_all();
    await vi.waitFor(() => expect(document.querySelector("#delete_files_go")).not.to.be.null);
    expect(document.body.textContent).to.contain("photo.png");
    (document.querySelector("#delete_files_go") as HTMLButtonElement).click();
    await saving;

    expect(calls.some((call) => call.method === "DELETE" && call.url.includes("delete_files=true"))).to.be.true;
    expect(await db.read_memo(500)).to.be.null;
  });

  it("should keep the files when told to keep them", async () => {
    await db.drop_database();
    await seed(501, "");
    serve_empty_memo_with_a_file(501);

    const saving = server_comm.save_all();
    await vi.waitFor(() => expect(document.querySelector("#delete_files_go")).not.to.be.null);
    const keep = Array.from(document.querySelectorAll("dialog button")).find(
      (button) => button.textContent === "Keep files"
    ) as HTMLButtonElement | undefined;
    expect(keep).not.to.be.undefined;
    keep!.click();
    await saving;

    expect(calls.some((call) => call.method === "DELETE" && call.url.includes("delete_files=false"))).to.be.true;
    expect(await db.read_memo(501)).to.be.null;
  });
});
