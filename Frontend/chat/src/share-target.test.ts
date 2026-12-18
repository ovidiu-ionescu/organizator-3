import { describe, expect, it } from "vitest";

import { read_shared_files, shared_id_from_url } from "./share-target";
import type { SharedCache } from "./share-target";

const ORIGIN = "https://example.test";
const ID = "5e1c1b9e-6a1a-4c2e-9a5e-2f6d3a7b8c9d";

class FakeCache implements SharedCache {
  private readonly entries = new Map<string, Response>();

  put(path: string, response: Response): void {
    this.entries.set(new URL(path, ORIGIN).href, response);
  }

  get size(): number {
    return this.entries.size;
  }

  async match(key: RequestInfo | URL): Promise<Response | undefined> {
    return this.entries.get(href(key))?.clone();
  }

  async delete(key: RequestInfo | URL): Promise<boolean> {
    return this.entries.delete(href(key));
  }

  async keys(): Promise<readonly Request[]> {
    return [...this.entries.keys()].map((url) => new Request(url));
  }
}

function href(key: RequestInfo | URL): string {
  if (typeof key === "string") return new URL(key, ORIGIN).href;
  if (key instanceof URL) return key.href;
  return key.url;
}

function stored_image(name: string, type: string, bytes = "png-bytes"): Response {
  return new Response(bytes, {
    headers: {
      "Content-Type": type,
      "X-File-Name": encodeURIComponent(name),
    },
  });
}

function stored_meta(count: number): Response {
  return new Response(JSON.stringify({ count }), {
    headers: { "Content-Type": "application/json" },
  });
}

describe("shared_id_from_url", () => {
  it("reads the share id from the query string", () => {
    expect(shared_id_from_url(`?share=${ID}`)).toBe(ID);
    expect(shared_id_from_url(`?foo=1&share=${ID}&bar=2`)).toBe(ID);
  });

  it("rejects anything that is not an id the worker put there", () => {
    expect(shared_id_from_url("")).toBeNull();
    expect(shared_id_from_url("?share=")).toBeNull();
    expect(shared_id_from_url("?other=1")).toBeNull();
    expect(shared_id_from_url("?share=../meta")).toBeNull();
    expect(shared_id_from_url("?share=a%2Fb")).toBeNull();
  });
});

describe("read_shared_files", () => {
  it("reads the stored images, keeps their names and types, and clears the cache", async () => {
    const cache = new FakeCache();
    cache.put(`/chat/__share/${ID}/meta`, stored_meta(2));
    cache.put(
      `/chat/__share/${ID}/0`,
      stored_image("screenshot.png", "image/png", "first"),
    );
    cache.put(
      `/chat/__share/${ID}/1`,
      stored_image("påske.jpg", "image/jpeg", "second"),
    );
    cache.put("/chat/__share/other-share/meta", stored_meta(1));

    const files = await read_shared_files(cache, ID);

    expect(files.map((file) => file.name)).toEqual(["screenshot.png", "påske.jpg"]);
    expect(files.map((file) => file.type)).toEqual(["image/png", "image/jpeg"]);
    expect(await files[0]?.text()).toBe("first");
    expect(await files[1]?.text()).toBe("second");
    // Only this share is deleted; another one still waiting is not touched.
    expect(cache.size).toBe(1);
  });

  it("returns nothing when there is no share under that id", async () => {
    expect(await read_shared_files(new FakeCache(), ID)).toEqual([]);
  });

  it("ignores a malformed count and still clears what was stored", async () => {
    const cache = new FakeCache();
    cache.put(
      `/chat/__share/${ID}/meta`,
      new Response(JSON.stringify({ count: "lots" })),
    );
    cache.put(`/chat/__share/${ID}/0`, stored_image("a.png", "image/png"));

    expect(await read_shared_files(cache, ID)).toEqual([]);
    expect(cache.size).toBe(0);
  });

  it("names an image whose stored name is missing", async () => {
    const cache = new FakeCache();
    cache.put(`/chat/__share/${ID}/meta`, stored_meta(1));
    cache.put(
      `/chat/__share/${ID}/0`,
      new Response("bytes", { headers: { "Content-Type": "image/png" } }),
    );

    const files = await read_shared_files(cache, ID);
    expect(files.map((file) => file.name)).toEqual(["shared-image-1"]);
  });
});
