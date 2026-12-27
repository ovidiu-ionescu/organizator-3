import {describe, expect, it} from "vitest";
import {extract_tags, has_all_tags, parse_search} from "@dom/memo_tags.js";

describe("Memo tags", () => {
  it("recognises hashtags in the memo text, including accented ones", () => {
    expect(extract_tags("Plan #work for #Muncă and #home-work")).to.deep.equal([
      "work",
      "munca",
      "home-work",
    ]);
    expect(extract_tags("foo#work ###work")).to.deep.equal([]);
  });

  it("treats #tag tokens in the search as tag filters and keeps the other words", () => {
    expect(parse_search("invoice #Work #urgent #work")).to.deep.equal({
      text: "invoice",
      tags: ["work", "urgent"],
    });
    expect(parse_search("#work")).to.deep.equal({ text: "", tags: ["work"] });
    expect(parse_search("plain words")).to.deep.equal({
      text: "plain words",
      tags: [],
    });
  });

  it("requires every requested tag", () => {
    const text = "Notes #work and #urgent";
    expect(has_all_tags(text, ["work"])).to.be.true;
    expect(has_all_tags(text, ["work", "urgent"])).to.be.true;
    expect(has_all_tags(text, ["work", "home"])).to.be.false;
    expect(has_all_tags("nothing tagged here", ["work"])).to.be.false;
  });
});
