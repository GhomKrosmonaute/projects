const KEY = "panels";
type Side = "left" | "right";

/** Widths chosen by the user, for every project of this computer. None: the default one. */
let widths = $state.raw<Partial<Record<Side, number>>>(read());

function read() {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
}

export const panels = {
  css: (side: Side) => (widths[side] ? `${widths[side]}px` : undefined),
  set(side: Side, width?: number) {
    widths = { ...widths, [side]: width && Math.round(width) };
    localStorage.setItem(KEY, JSON.stringify(widths));
  },
};
