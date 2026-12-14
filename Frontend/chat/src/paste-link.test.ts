import { describe, expect, it } from "vitest";

import { markdown_link_for_paste } from "./paste-link";

describe("markdown_link_for_paste", () => {
  it("turns an http or https URL into a link labelled with its host", () => {
    expect(markdown_link_for_paste("https://example.org/a/b?q=1")).toBe(
      "[example.org](https://example.org/a/b?q=1)",
    );
    expect(markdown_link_for_paste("http://example.org")).toBe(
      "[example.org](http://example.org)",
    );
  });

  it("trims the whitespace a clipboard often carries", () => {
    expect(markdown_link_for_paste("  https://example.org/x  ")).toBe(
      "[example.org](https://example.org/x)",
    );
  });

  it("leaves prose alone, even when it contains a URL", () => {
    expect(markdown_link_for_paste("see https://example.org")).toBeNull();
    expect(markdown_link_for_paste("")).toBeNull();
    expect(markdown_link_for_paste("/relative/path")).toBeNull();
    expect(markdown_link_for_paste("example.org")).toBeNull();
  });

  it("leaves an unparseable value to the browser", () => {
    expect(markdown_link_for_paste("https://")).toBeNull();
    expect(markdown_link_for_paste("https://exa mple.org")).toBeNull();
  });
});
