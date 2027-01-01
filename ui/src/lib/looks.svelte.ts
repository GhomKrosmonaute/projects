import type { AgentInfo } from "./api";

const PALETTE = ["#7c87ff", "#3cc47c", "#ffc53d", "#ee6fb5", "#4cc3e6", "#b48bf2", "#f5805f", "#8fd14f"];

/** Always the same color for the same name, on every computer. */
export function colorOf(name: string) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return PALETTE[h % PALETTE.length];
}

export function initials(name: string) {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const pair = words.length > 1 ? words[0][0] + words[1][0] : (words[0] ?? "?").slice(0, 2);
  return pair.toUpperCase();
}

let colors = $state.raw<Record<string, string>>({});
export const looks = {
  learn: (agents: AgentInfo[]) =>
    void (colors = Object.fromEntries(agents.flatMap((a) => (a.color ? [[a.id, a.color]] : [])))),
  agent: (id: string) => colors[id] ?? colorOf(id),
};
