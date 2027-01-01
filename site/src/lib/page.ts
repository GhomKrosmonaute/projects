const $ = <T extends Element = HTMLElement>(s: string) => document.querySelector<T>(s)!;
const $$ = <T extends Element = HTMLElement>(s: string) => [...document.querySelectorAll<T>(s)];

// Relay demo: 0 Claude works, 1 limit, 2 to 5 Antigravity, 6 its turn is over, 7 and 8 back to Claude.
const app = $(".app");
const play = $<HTMLButtonElement>("[data-play]");
const drain = play.textContent!;
const gauge = $(".gauge i");
const level = $(".quota output");
const state = $("[data-state]");
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const wait = (ms: number) => new Promise((r) => setTimeout(r, calm ? 0 : ms));
let touched = false;

function quota(percent: number) {
  gauge.style.width = `${percent}%`;
  level.textContent = `${percent} %`;
}
function show(stage: number) {
  app.dataset.stage = String(stage);
  for (const e of $$(".term [data-at]")) e.classList.toggle("in", Number(e.dataset.at) <= stage);
  const agy = stage >= 2 && stage < 7;
  for (const e of $$(".app [data-agent]")) e.textContent = agy ? "Antigravity" : "Claude Code";
  state.textContent = state.dataset[stage === 1 ? "out" : stage === 6 ? "waiting" : "working"]!;
  const term = $(".term");
  term.scrollTop = term.scrollHeight;
}
async function next() {
  play.disabled = true;
  const stage = Number(app.dataset.stage);
  if (stage === 0) {
    quota(0);
    await wait(900);
    for (const [s, ms] of [[1, 1000], [2, 900], [3, 1000], [4, 1000], [5, 900], [6, 0]]) {
      show(s);
      await wait(ms);
    }
    play.textContent = play.dataset.refill!;
  } else if (stage === 6) {
    quota(100);
    await wait(800);
    show(7);
    await wait(900);
    show(8);
    play.textContent = play.dataset.again!;
  } else {
    quota(34);
    show(0);
    play.textContent = drain;
  }
  play.disabled = false;
}
play.addEventListener("click", () => {
  touched = true;
  next();
});
// Plays once by itself when the window is in view.
if (!calm) {
  const seen = new IntersectionObserver(
    ([e]) => {
      if (!e.isIntersecting) return;
      seen.disconnect();
      setTimeout(() => !touched && next(), 1500);
    },
    { threshold: 0.6 },
  );
  seen.observe(app);
}

// Suggestion demo
const before = "fn total(prices: &[f64]) -> f64 {\n    ";
const ghost = "let sum: f64 = prices.iter().sum();\n    let discount = if sum > 100.0 { 0.9 } else { 1.0 };\n    sum * discount\n}";
const code = $("[data-code]");
const accept = $<HTMLButtonElement>("[data-accept]");
const acceptLabel = accept.textContent!;
let taken = 0;
let scope = 1;
function kept() {
  const rest = ghost.slice(taken);
  if (scope === 2) return rest.length;
  return (scope === 0 ? /^\s*\S+/ : /^\s*[^\n]+/).exec(rest)?.[0].length ?? 0;
}
function draw() {
  const mark = document.createElement("mark");
  mark.textContent = ghost.slice(taken, taken + kept());
  const rest = document.createElement("i");
  rest.append(mark, ghost.slice(taken + kept()));
  code.replaceChildren(before + ghost.slice(0, taken), rest);
  accept.textContent = taken < ghost.length ? acceptLabel : accept.dataset.reset!;
  for (const b of $$("[data-scope]")) b.setAttribute("aria-pressed", String(Number(b.dataset.scope) === scope));
}
function take() {
  taken = taken < ghost.length ? taken + kept() : 0;
  draw();
}
function move(by: number) {
  const to = Math.min(2, Math.max(0, scope + by));
  if (to === scope || taken >= ghost.length) return false;
  scope = to;
  draw();
  return true;
}
for (const b of $$("[data-scope]")) b.addEventListener("click", () => move(Number(b.dataset.scope) - scope));
accept.addEventListener("click", take);
let last = 0;
code.addEventListener(
  "wheel",
  (e) => {
    if (!(e.target as Element).closest("i")) return;
    // One notch, one step. At either end the page scrolls as usual.
    if (e.timeStamp - last < 180) return e.preventDefault();
    if (move(Math.sign(e.deltaY))) {
      last = e.timeStamp;
      e.preventDefault();
    }
  },
  { passive: false },
);
code.parentElement!.addEventListener("keydown", (e) => {
  const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (e.ctrlKey && by) {
    move(by);
    e.preventDefault();
  } else if (e.key === "Tab" && !e.shiftKey && taken < ghost.length) {
    take();
    e.preventDefault();
  } else if (e.key === "Escape") code.parentElement!.blur();
});
draw();

// Worktrees
function pick(button: HTMLElement) {
  const info = JSON.parse(button.dataset.info!);
  for (const b of $$("[data-pick]")) b.setAttribute("aria-pressed", String(b === button));
  for (const h of $$("[data-head]")) h.classList.toggle("on", h.dataset.head === button.dataset.pick);
  for (const d of $$("[data-f]")) d.textContent = info[d.dataset.f!];
}
for (const b of $$("[data-pick]")) b.addEventListener("click", () => pick(b));
for (const h of $$("[data-head]")) h.addEventListener("click", () => pick($(`[data-pick="${h.dataset.head}"]`)));
pick($('[data-pick="1"]'));

// Agent definition
const form = $<HTMLFormElement>(".maker");
const list = (s: string) => `[${s.trim().split(/\s+/).filter(Boolean).map((w) => JSON.stringify(w)).join(", ")}]`;
function define() {
  const { name, command, skip } = Object.fromEntries(new FormData(form)) as Record<string, string>;
  const id = name.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "agent";
  $("[data-file]").textContent = `agents/${id}.toml`;
  $("[data-toml]").textContent = `schema = 1\nid = "${id}"\nname = ${JSON.stringify(name)}\n\n[launch]\ncommand = ${list(command)}\nskip_permissions_args = ${list(skip)}\nprompt_args = ["{prompt}"]`;
}
form.addEventListener("input", define);
form.addEventListener("submit", (e) => e.preventDefault());
define();

for (const b of $$("[data-copy]"))
  b.addEventListener("click", async () => {
    await navigator.clipboard.writeText(b.dataset.copy!);
    b.textContent = b.dataset.done!;
  });

// Direct links to the files of the latest release; without them, the links lead to its page.
const kinds: Record<string, RegExp> = {
  msi: /\.msi$/,
  arm: /aarch64\.dmg$/,
  intel: /x64\.dmg$/,
  appimage: /\.AppImage$/,
  deb: /\.deb$/,
  rpm: /\.rpm$/,
};
const agent = navigator.userAgent;
const system = /Windows/.test(agent) ? "Windows" : /Macintosh/.test(agent) ? "macOS" : /Linux(?!.*Android)/.test(agent) ? "Linux" : "";
const mine = document.querySelector<HTMLElement>(`[data-system="${system}"]`);
if (mine) {
  mine.classList.add("mine");
  mine.parentElement!.prepend(mine);
  for (const a of $$<HTMLAnchorElement>("[data-download]")) {
    a.textContent = `${a.dataset.label} ${system}`;
    a.href = "#get";
  }
}
fetch("https://api.github.com/repos/GhomKrosmonaute/projects/releases/latest")
  .then((r) => (r.ok ? r.json() : { assets: [] }))
  .then(({ assets }: { assets: { name: string; browser_download_url: string }[] }) => {
    for (const a of $$<HTMLAnchorElement>("[data-file-kind]")) {
      const file = assets.find((f) => kinds[a.dataset.fileKind!].test(f.name));
      if (file) a.href = file.browser_download_url;
    }
  })
  .catch(() => {});
