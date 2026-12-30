import {describe, it, expect, afterEach, beforeEach, vi} from "vitest";
import * as db from "@dom/memo_db.js";
import "@dom/memo-editor.js";
import {raspandac} from "@dom/events.js";
import {load_route, searchMemos, toggleMemoGraph} from "@dom/memo-router.js";
import type {CacheMemo} from "@dom/memo_interfaces.js";

// The links graph on the memo search screen: all memos when the search box is empty, only the
// search hits when it is not, and nothing at all when the graph would have a single node.

const real_fetch = globalThis.fetch;
const requester = {id: 1, name: "alice"};

const reply = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: {"Content-Type": "application/json"},
  });

const titles_page = () => {
  document.body.innerHTML = `
    <section id="memoTitles" page>
      <nav>
        <input id="searchCriteria">
        <button id="graph_button" type="button" aria-expanded="false"></button>
      </nav>
      <div id="memo_links_graph" hidden></div>
      <details id="titles_info">
        <summary><span id="titles_info_summary">Memos from the server</span></summary>
        <p id="titles_info_message"></p>
      </details>
      <ul id="memoTitlesList"></ul>
    </section>`;
};

const title_dto = (id: number, title: string) => ({
  id,
  title,
  user_id: requester.id,
  savetime: 1,
});

describe("the memo search graph", () => {
  const seeded: number[] = [];

  const seed = async (id: number, text: string) => {
    const transaction = await db.get_memo_write_transaction();
    const memo: CacheMemo = {
      id,
      local: {id, text},
      server: {id, text},
    };
    await db.raw_write_memo(transaction, memo);
    seeded.push(id);
  };

  const server_memo = (id: number, text: string) => {
    const [title, ...rest] = text.split("\n");
    return {
      memo: {
        id,
        title,
        memotext: `\n${rest.join("\n")}`,
        savetime: 1,
        user: requester,
        access_level: 3,
      },
      requester,
    };
  };

  beforeEach(() => {
    document.body.innerHTML = "";
    history.replaceState(null, "", "/memo/");
  });

  afterEach(async () => {
    document.body.innerHTML = "";
    history.replaceState(null, "", "/");
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    for (const id of seeded.splice(0)) {
      await db.delete_memo(id).catch(() => undefined);
    }
  });

  it("should build the graph for all memos with no criteria, skipping isolated memos", async () => {
    const source = 8101;
    const target = 8102;
    const isolated = 8103;
    await seed(source, `# Link source\n[go](/memo/${target})`);
    await seed(isolated, "# Link isolated");

    const fetched: number[] = [];
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      const address = String(url);
      if (address.includes("/organizator/memo/?")) {
        return reply({
          memos: [
            title_dto(source, "# Link source"),
            title_dto(target, "# Link target"),
            title_dto(isolated, "# Link isolated"),
          ],
          requester,
        });
      }
      const memo_match = address.match(/\/organizator\/memo\/(\d+)\?/);
      if (memo_match) {
        const id = Number(memo_match[1]);
        fetched.push(id);
        return reply(server_memo(target, `# Link target\n[back](/memo/${source})`));
      }
      return real_fetch(url, init);
    });
    titles_page();
    load_route();
    await vi.waitFor(() =>
      expect(document.getElementById(`memo_title_link_${source}`)).not.to.be.null
    );

    await toggleMemoGraph();

    expect(fetched).to.deep.equal([target]);
    const panel = document.getElementById("memo_links_graph")!;
    expect(panel.hidden).to.equal(false);
    expect(panel.querySelector(`g[id="memo-${source}"]`)).not.to.be.null;
    expect(panel.querySelector(`g[id="memo-${target}"]`)).not.to.be.null;
    expect(panel.querySelector(`g[id="memo-${isolated}"]`)).to.be.null;
    expect(panel.textContent).to.contain("Link source");
    expect(panel.textContent).to.contain("Link target");
    expect(panel.textContent).not.to.contain("Link isolated");
    expect(document.getElementById("graph_button")!.getAttribute("aria-expanded")).to.equal("true");

    // Pressing the button again puts the graph away.
    await toggleMemoGraph();
    expect(panel.hidden).to.equal(true);
    expect(panel.childElementCount).to.equal(0);
    expect(document.getElementById("graph_button")!.getAttribute("aria-expanded")).to.equal("false");
  });

  it("should limit the graph to the memos returned by the search", async () => {
    const a = 8201;
    const b = 8202;
    const isolated = 8203;
    const outside = 8204;
    await seed(a, `# Match A\n[to b](/memo/${b})\n[outside](/memo/${outside})`);
    await seed(b, `# Match B\n[to a](/memo/${a})`);
    await seed(isolated, "# Match C");
    await seed(outside, `# Not returned\n[to a](/memo/${a})`);

    let searches = 0;
    const all_titles = [
      title_dto(a, "# Match A"),
      title_dto(b, "# Match B"),
      title_dto(isolated, "# Match C"),
      title_dto(outside, "# Not returned"),
    ];
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      const address = String(url);
      if (address.includes("/organizator/memo/search")) {
        searches++;
        return reply({memos: all_titles.slice(0, 3), requester});
      }
      if (address.includes("/organizator/memo/?")) {
        return reply({memos: all_titles, requester});
      }
      return real_fetch(url, init);
    });
    titles_page();
    load_route();
    await vi.waitFor(() =>
      expect(document.getElementById(`memo_title_link_${a}`)).not.to.be.null
    );

    const criteria = document.getElementById("searchCriteria") as HTMLInputElement;
    criteria.value = "match";
    await searchMemos();
    await toggleMemoGraph();

    // The graph reused the search's own hits rather than asking the server again.
    expect(searches).to.equal(1);
    const panel = document.getElementById("memo_links_graph")!;
    expect(panel.hidden).to.equal(false);
    expect(panel.querySelectorAll("g.node").length).to.equal(2);
    expect(panel.querySelector(`g[id="memo-${a}"]`)).not.to.be.null;
    expect(panel.querySelector(`g[id="memo-${b}"]`)).not.to.be.null;
    expect(panel.querySelector(`g[id="memo-${isolated}"]`)).to.be.null;
    // A linked memo the search did not return is outside the graph too.
    expect(panel.querySelector(`g[id="memo-${outside}"]`)).to.be.null;
    expect(panel.querySelectorAll("g.edge").length).to.equal(2);

    const emitted = vi.spyOn(raspandac, "emit").mockImplementation(() => undefined);
    panel
      .querySelector(`g[id="memo-${b}"]`)!
      .dispatchEvent(new MouseEvent("click", {bubbles: true}));
    expect(emitted).toHaveBeenCalledWith("navigate", `/memo/${b}`);
  });

  it("should not show a graph when only one memo is in it", async () => {
    const only = 8301;
    await seed(only, "# Only memo");

    let searches = 0;
    vi.stubGlobal("fetch", async (url: string, init?: RequestInit) => {
      const address = String(url);
      if (address.includes("/organizator/memo/search")) {
        searches++;
        return reply({memos: [title_dto(only, "# Only memo")], requester});
      }
      if (address.includes("/organizator/memo/?")) {
        return reply({memos: [title_dto(only, "# Only memo")], requester});
      }
      return real_fetch(url, init);
    });
    titles_page();
    load_route();
    await vi.waitFor(() =>
      expect(document.getElementById(`memo_title_link_${only}`)).not.to.be.null
    );

    (document.getElementById("searchCriteria") as HTMLInputElement).value = "only-one";
    await toggleMemoGraph();

    expect(searches).to.equal(1);
    const panel = document.getElementById("memo_links_graph")!;
    expect(panel.hidden).to.equal(true);
    expect(panel.querySelectorAll("g.node").length).to.equal(0);
    expect(document.getElementById("graph_button")!.getAttribute("aria-expanded")).to.equal("false");
  });
});
