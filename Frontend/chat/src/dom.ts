export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (className !== "") element.className = className;
  if (text !== "") element.textContent = text;
  return element;
}

export function button(label: string, className = "button", type: "button" | "submit" = "button") {
  const control = el("button", className, label);
  control.type = type;
  return control;
}

export function format_time(millis: number): string {
  return new Date(millis).toLocaleString([], {
    dateStyle: "short",
    timeStyle: "short",
  });
}

export function format_size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} kB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
