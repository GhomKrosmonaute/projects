import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";

/** The colors people can change. The others come from them. */
export const ROLES = ["rail", "side", "main", "text", "muted", "accent", "sun", "danger"] as const;
export type Role = (typeof ROLES)[number];
type Colors = Record<Role, string>;

export interface Theme {
  base?: string;
  font?: string;
  code_font?: string;
  code_size?: number;
  zoom?: number;
  spacing?: number;
  rounding?: number;
  wallpaper?: { file: string; opacity: number; blur: number };
  colors?: Record<string, Partial<Colors>>;
}

const DARK = { sun: "#ffc53d", danger: "#ff8a8e" };
const LIGHT = { sun: "#8f5b00", danger: "#b3262d" };
type Id = "ghom" | "graphite" | "forest" | "plum" | "ember" | "contrast" | "paper" | "mint";
/** The first one is the default. */
export const THEMES: { id: Id; colors: Colors }[] = [
  { id: "ghom", colors: { rail: "#181930", side: "#1f213a", main: "#272945", text: "#dfe1f4", muted: "#a8abcf", accent: "#5865f2", ...DARK } },
  { id: "graphite", colors: { rail: "#17181a", side: "#1e1f22", main: "#27292d", text: "#dcdee2", muted: "#a2a6ae", accent: "#4f7df0", ...DARK } },
  { id: "forest", colors: { rail: "#0f1f1b", side: "#142823", main: "#1b332c", text: "#dcece4", muted: "#9dbcae", accent: "#1c8561", ...DARK } },
  { id: "plum", colors: { rail: "#22142a", side: "#2b1a35", main: "#362242", text: "#efe2f3", muted: "#c0a5ca", accent: "#b4479c", ...DARK } },
  { id: "ember", colors: { rail: "#211614", side: "#2b1d1a", main: "#372622", text: "#f3e6e1", muted: "#c8aaa1", accent: "#c4502f", ...DARK } },
  { id: "contrast", colors: { rail: "#000000", side: "#000000", main: "#0c0c0c", text: "#ffffff", muted: "#d0d0d0", accent: "#3f6bff", sun: "#ffd400", danger: "#ff9a9a" } },
  { id: "paper", colors: { rail: "#dfe1e8", side: "#eceef3", main: "#fafbfd", text: "#272a3d", muted: "#585d78", accent: "#4a57e0", ...LIGHT } },
  { id: "mint", colors: { rail: "#cfe3da", side: "#e0efe8", main: "#f4fbf7", text: "#1d3129", muted: "#4a665a", accent: "#12775a", ...LIGHT } },
];

export const LIMITS = { code_size: [10, 22], zoom: [0.75, 1.6], spacing: [0.6, 1.6], rounding: [0, 2], opacity: [0, 0.9], blur: [0, 30] } as const;
export const DEFAULTS = { code_size: 13, zoom: 1, spacing: 1, rounding: 1 };
const SANS = '"Rubik Variable", "Noto Sans", "Segoe UI", system-ui, sans-serif';
const MONO = '"JetBrains Mono", "Cascadia Mono", "DejaVu Sans Mono", Menlo, Consolas, monospace';

const channels = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
export function luminance(hex: string) {
  const [r, g, b] = channels(hex).map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function contrast(a: string, b: string) {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}
/** `part` of `b` in `a`. */
function mix(a: string, b: string, part: number) {
  const other = channels(b);
  return `#${channels(a).map((v, i) => Math.round(v + (other[i] - v) * part).toString(16).padStart(2, "0")).join("")}`;
}
export const isColor = (s: unknown): s is string => typeof s === "string" && /^#[0-9a-f]{6}$/i.test(s);
/** The file can come from another version, or from a text editor. */
const within = (key: keyof typeof LIMITS, v: unknown, otherwise: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(LIMITS[key][1], Math.max(LIMITS[key][0], v)) : otherwise;
const family = (name?: string) => (name ? `"${name.replace(/["\\]/g, "")}", ` : "");

const KEY = "theme";
function remembered(): Theme {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {
    return {};
  }
}

let current = $state.raw<Theme>(remembered());
const preset = $derived(THEMES.find((p) => p.id === current.base) ?? THEMES[0]);
const colors = $derived.by(() => {
  const own = Object.entries(current.colors?.[preset.id] ?? {}).filter(([role, c]) => ROLES.includes(role as Role) && isColor(c));
  return { ...preset.colors, ...Object.fromEntries(own) } as Colors;
});
const light = $derived(luminance(colors.main) > 0.3);
const onColor = (c: string) => (contrast(c, "#ffffff") >= 3.6 || contrast(c, "#ffffff") > contrast(c, "#14152b") ? "#ffffff" : "#14152b");

const css = $derived.by(() => {
  const { main, text, accent, sun, danger } = colors;
  const strong = light ? mix(text, "#000000", 0.6) : mix(text, "#ffffff", 0.9);
  const see = 1 - (image ? within("opacity", current.wallpaper?.opacity, 0) : 0);
  const through = (c: string) => `rgb(${channels(c).join(" ")} / ${see})`;
  return {
    ...Object.fromEntries(ROLES.map((r) => [`--${r}`, colors[r]])),
    "--rail-bg": through(colors.rail),
    "--side-bg": through(colors.side),
    "--main-bg": through(main),
    "--hover": mix(main, mix(accent, text, 0.5), 0.1),
    "--line": mix(main, mix(accent, text, 0.5), 0.2),
    // Fields that look like what is behind them get an outline.
    "--edge": contrast(colors.rail, colors.side) < 1.04 || contrast(colors.rail, main) < 1.04 ? mix(main, colors.muted, 0.6) : "transparent",
    "--strong": strong,
    "--soft": mix(accent, strong, 0.5),
    "--good": light ? "#17754a" : "#6fe0a3",
    "--accent-hover": mix(accent, onColor(accent) === "#ffffff" ? "#ffffff" : "#000000", 0.1),
    "--on-accent": onColor(accent),
    "--on-sun": onColor(sun),
    "--on-danger": onColor(danger),
    "--space": String(within("spacing", current.spacing, 1)),
    "--round": String(within("rounding", current.rounding, 1)),
    "--sans": family(current.font) + SANS,
    "--mono": family(current.code_font) + MONO,
    "--code": `${within("code_size", current.code_size, DEFAULTS.code_size)}px`,
    "--wallpaper": image ? `url("${image}")` : "none",
    "--blur": `${within("blur", current.wallpaper?.blur, 0)}px`,
    "color-scheme": light ? "light" : "dark",
  };
});

/** Address of the image, once read. */
let image = $state("");
let imageFile = "";
async function readImage() {
  const file = current.wallpaper?.file ?? "";
  if (file === imageFile) return;
  imageFile = file;
  const bytes = file ? await api.wallpaper(file).catch(() => null) : null;
  if (imageFile !== file) return;
  // Not here yet: the drive brings it after the theme, which is then read again.
  if (file && !bytes) imageFile = "";
  if (image) URL.revokeObjectURL(image);
  image = bytes ? URL.createObjectURL(new Blob([bytes])) : "";
}

let failed: (e: unknown) => void = console.error;
let timer: ReturnType<typeof setTimeout> | undefined;
function show(next: Theme) {
  current = next;
  localStorage.setItem(KEY, JSON.stringify(next));
  void readImage();
}
async function load() {
  // What is being changed here is newer.
  if (timer) return;
  const next = await api.theme();
  if (!timer) show(next);
}

export const theme = {
  get value() {
    return current;
  },
  get base() {
    return preset.id;
  },
  get colors() {
    return colors;
  },
  get light() {
    return light;
  },
  get css() {
    return css;
  },
  /** Shown at once, written when the changes stop. */
  set(change: Partial<Theme>) {
    show({ ...current, ...change });
    clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      api.saveTheme(current).catch(failed);
    }, 400);
  },
  setColor(role: Role, color?: string) {
    const own = { ...current.colors?.[preset.id] };
    if (color) own[role] = color;
    else delete own[role];
    theme.setColors(own);
  },
  setColors(own: Partial<Colors>) {
    const all = { ...current.colors, [preset.id]: own };
    if (!Object.keys(own).length) delete all[preset.id];
    theme.set({ colors: all });
  },
  reload: () => load().catch((e) => failed(e)),
  /** Called once, by the application. */
  start(onerror: (e: unknown) => void) {
    failed = onerror;
    void theme.reload();
    $effect(() => {
      for (const [name, value] of Object.entries(css)) document.documentElement.style.setProperty(name, value);
    });
    const zoom = $derived(within("zoom", current.zoom, 1));
    $effect(() => void getCurrentWebview().setZoom(zoom).catch(failed));
    $effect(() => {
      const stop = listen("theme", theme.reload);
      return () => void stop.then((f) => f());
    });
  },
};
