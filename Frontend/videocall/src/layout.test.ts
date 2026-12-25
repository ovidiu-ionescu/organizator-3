import { describe, expect, it } from "vitest";

import { grid_shape } from "./layout";

describe("grid_shape", () => {
  it("gives one caller the whole video area", () => {
    expect(grid_shape(1, 900, 600)).toEqual({ columns: 1, rows: 1 });
  });

  it("puts two callers side by side on a landscape screen and stacked on a phone", () => {
    expect(grid_shape(2, 900, 600)).toEqual({ columns: 2, rows: 1 });
    expect(grid_shape(2, 360, 640)).toEqual({ columns: 1, rows: 2 });
  });

  it("divides four callers into a two by two gallery", () => {
    expect(grid_shape(4, 900, 600)).toEqual({ columns: 2, rows: 2 });
    expect(grid_shape(4, 360, 640)).toEqual({ columns: 2, rows: 2 });
  });

  it("turns wider galleries of many callers with the screen", () => {
    expect(grid_shape(6, 900, 600)).toEqual({ columns: 3, rows: 2 });
    expect(grid_shape(6, 360, 640)).toEqual({ columns: 2, rows: 3 });
  });
});
