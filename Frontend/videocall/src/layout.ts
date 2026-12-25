export interface GridShape {
  columns: number;
  rows: number;
}

/**
 * The rows and columns a gallery of `count` remote tiles uses, so the tiles divide the whole
 * video area between them. The shape is roughly square and turns with the container: a tall
 * phone screen stacks two callers rather than putting them side by side.
 */
export function grid_shape(count: number, width: number, height: number): GridShape {
  const tiles = Math.max(1, Math.floor(count));
  let columns = Math.ceil(Math.sqrt(tiles));
  let rows = Math.ceil(tiles / columns);
  if (width > 0 && height > width) {
    [columns, rows] = [rows, columns];
  }
  return { columns, rows };
}
