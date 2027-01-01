<script lang="ts">
  import Empty from "./Empty.svelte";
  import Icon from "./Icon.svelte";
  import type { Change, Commit, Ref, Worktree } from "./lib/api";
  import type { Action, MenuAt } from "./lib/actions";
  import { ago, date, t } from "./lib/i18n.svelte";
  import { theme } from "./lib/theme.svelte";

  let {
    commits,
    worktrees,
    current,
    more,
    changes,
    actions,
    refActions,
    groupActions,
    onmenu,
    oncopy,
    onpending,
    onopen,
    onmore,
  }: {
    commits: Commit[];
    worktrees: Worktree[];
    current: string;
    more: boolean;
    changes: Change[];
    actions: (c: Commit) => Action[];
    refActions: (r: Ref, c: Commit) => Action[];
    groupActions: (commits: Commit[]) => Action[];
    onmenu: (menu: MenuAt) => void;
    oncopy: (text: string) => void;
    /** The changes that are not committed yet. */
    onpending: () => void;
    onopen: (c: Commit) => void;
    onmore: () => void;
  } = $props();

  const W = 14;
  const H = $derived(Math.round(30 * parseFloat(theme.css["--space"])));
  const COLORS = ["#7c87ff", "#3cc47c", "#ffc53d", "#ee6fb5", "#4cc3e6", "#b48bf2", "#f5805f"];
  const x = (lane: number) => 10 + lane * W;
  const color = (lane: number) => COLORS[lane % COLORS.length];
  // From the top edge to the dot, or from the dot to the bottom edge.
  const curve = (x1: number, y1: number, x2: number, y2: number) =>
    `M${x1} ${y1}C${x1} ${(y1 + y2) / 2} ${x2} ${(y1 + y2) / 2} ${x2} ${y2}`;

  // Beyond twelve lanes, the lines leave no room for the text.
  const width = $derived(
    x(Math.min(12, Math.max(0, ...commits.map((c) => Math.max(c.lane, ...c.through, ...c.down))))) + 10,
  );
  const heads = $derived(new Set(worktrees.map((w) => w.head)));
  const head = $derived(worktrees.find((w) => w.path === current)?.head);
  const checkedOut = $derived(new Set(worktrees.map((w) => w.branch)));

  let picked = $state<string[]>([]);
  let anchor = "";
  // A commit can disappear at any time: rewritten, or its branch deleted.
  const chosen = $derived(commits.filter((c) => c.hash && picked.includes(c.hash)));

  function click(e: MouseEvent, c: Commit) {
    if (!c.hash) {
      picked = [];
      return onpending();
    }
    if (e.shiftKey) return extend(c);
    anchor = c.hash;
    if (e.ctrlKey || e.metaKey) {
      picked = picked.includes(c.hash) ? picked.filter((h) => h !== c.hash) : [...picked, c.hash];
      return;
    }
    picked = [c.hash];
    onopen(c);
  }
  function extend(c: Commit) {
    const from = commits.findIndex((o) => o.hash === (anchor || c.hash));
    const to = commits.indexOf(c);
    if (from < 0) return;
    picked = commits.slice(Math.min(from, to), Math.max(from, to) + 1).flatMap((o) => o.hash || []);
  }
  function openMenu(e: MouseEvent, c: Commit, ref?: Ref) {
    e.preventDefault();
    e.stopPropagation();
    // From the keyboard, there is no pointer position.
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const at = { x: e.clientX || box.left, y: e.clientY || box.bottom };
    if (ref) return onmenu({ ...at, items: refActions(ref, c) });
    if (c.hash && !picked.includes(c.hash)) [picked, anchor] = [[c.hash], c.hash];
    onmenu({ ...at, items: c.hash && chosen.length > 1 ? groupActions(chosen) : actions(c) });
  }
  function groupMenu(e: MouseEvent) {
    e.stopPropagation();
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onmenu({ x: box.left, y: box.top - 8, items: groupActions(chosen), above: true });
  }
  function onkeydown(e: KeyboardEvent) {
    const row = (e.target as HTMLElement).closest<HTMLElement>(".commit");
    if (e.key === "Escape") picked = [];
    else if ((e.ctrlKey || e.metaKey) && e.key === "c" && chosen.length) oncopy(chosen.map((c) => c.hash).join("\n"));
    else if (row && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      const next = (e.key === "ArrowDown" ? row.nextElementSibling : row.previousElementSibling) as HTMLElement | null;
      if (!next?.matches(".commit")) return;
      next.focus();
      const at = (node: HTMLElement) => commits[[...node.parentElement!.children].indexOf(node)];
      if (e.shiftKey) {
        if (!picked.length) anchor = at(row).hash;
        extend(at(next));
      }
    } else return;
    e.preventDefault();
  }

  const count = (...kinds: Change["kind"][]) => changes.filter((c) => kinds.includes(c.kind)).length;
  const totals = $derived(
    [
      ["new", "+", count("added", "untracked")],
      ["edited", "~", count("modified", "renamed", "conflict")],
      ["gone", "−", count("deleted")],
    ].filter(([, , n]) => n),
  );
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="graph" {onkeydown}>
  {#each commits as c (c.hash)}
    {const wip = $derived(!c.hash)}
    <button
      class={["commit", wip && "wip", c.hash && picked.includes(c.hash) && "picked"]}
      style:height={`${H}px`}
      title={wip ? t("showChanges") : `${c.subject}\n${c.author}, ${date(c.time)}\n${c.hash.slice(0, 10)}\n\n${t("selectHint")}`}
      aria-pressed={wip ? undefined : picked.includes(c.hash)}
      onclick={(e) => click(e, c)}
      oncontextmenu={(e) => openMenu(e, c)}
    >
      <svg {width} height={H} aria-hidden="true">
        {#each c.through as l}<path d={`M${x(l)} 0V${H}`} stroke={color(l)} />{/each}
        {#each c.up as l}<path d={curve(x(l), 0, x(c.lane), H / 2)} stroke={color(l)} />{/each}
        {#each c.down as l}<path d={curve(x(c.lane), H / 2, x(l), H)} stroke={color(l)} />{/each}
        {#if wip}
          <circle class="here dashed" cx={x(c.lane)} cy={H / 2} r="6" stroke={color(c.lane)} />
        {:else}
          {#if heads.has(c.hash)}<circle class="here" cx={x(c.lane)} cy={H / 2} r="7" stroke={color(c.lane)} />{/if}
          <circle cx={x(c.lane)} cy={H / 2} r="4" fill={c.hash === head ? "var(--strong)" : color(c.lane)} />
        {/if}
      </svg>
      {#each c.refs.slice(0, 3) as r}
        <span
          class={["ref", "cut", r.kind, r.name.length < 9 && "short", r.kind === "branch" && checkedOut.has(r.name) && "out"]}
          oncontextmenu={(e) => openMenu(e, c, r)}
          ondblclick={() => refActions(r, c).find((a) => a.main)?.run?.()}>{r.name}</span
        >
      {/each}
      {#if c.refs.length > 3}<span class="ref">+{c.refs.length - 3}</span>{/if}
      {#if wip}
        <span class="subject cut">{t("pendingChanges")}</span>
        {#each totals as [kind, sign, n]}<span class={["total", kind]}>{sign}{n}</span>{/each}
      {:else}
        <span class="subject cut">{c.subject}</span>
        <small>{ago(c.time)}</small>
      {/if}
    </button>
  {:else}
    <Empty icon="commit" text={t("noCommits")} />
  {/each}
  {#if more}<button class="quiet more" onclick={onmore}>{t("more")}</button>{/if}
</div>

{#if chosen.length > 1}
  <div class="bar">
    <span class="cut" role="status">{t("selectedCommits", { count: String(chosen.length) })}</span>
    <button class="primary" aria-haspopup="menu" onclick={groupMenu}>{t("actions")}</button>
    <button class="icon" title={t("clearSelection")} aria-label={t("clearSelection")} onclick={() => (picked = [])}><Icon name="close" size={14} /></button>
  </div>
{/if}

<style>
  .graph {
    flex: 1;
    overflow: hidden auto;
    container-type: inline-size;
  }
  .commit {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px 0 0;
    text-align: left;
    border-radius: 0;
  }
  .commit:hover {
    background: var(--hover);
  }
  svg {
    flex: none;
  }
  path {
    fill: none;
    stroke-width: 2;
  }
  .here {
    fill: var(--side);
    stroke-width: 2;
  }
  .ref {
    flex: 0 1 auto;
    min-width: 28px;
    max-width: 130px;
    padding: 1px 6px;
    border-radius: 6px;
    background: var(--line);
    font-size: 12px;
    font-weight: 500;
  }
  .short {
    flex-shrink: 0;
  }
  .remote {
    color: var(--muted);
  }
  .tag {
    background: var(--sun);
    color: var(--on-sun);
  }
  .out {
    background: var(--accent);
    color: #fff;
  }
  .subject {
    flex: 1 1 0;
    min-width: 35%;
  }
  small {
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .more {
    margin: 10px;
  }
  @container (width < 340px) {
    small {
      display: none;
    }
  }
  .picked,
  .picked:hover {
    background: color-mix(in srgb, var(--accent) 32%, transparent);
  }
  .wip .subject {
    font-style: italic;
    color: var(--strong);
  }
  .dashed {
    stroke-dasharray: 3 2.3;
  }
  .stash {
    background: none;
    box-shadow: inset 0 0 0 1px var(--muted);
  }
  .total {
    flex: none;
    font-size: 12px;
    font-weight: 600;
  }
  .new {
    color: var(--good);
  }
  .edited {
    color: var(--sun);
  }
  .gone {
    color: var(--danger);
  }
  .bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-top: 1px solid var(--line);
  }
  .bar span {
    flex: 1;
  }
  .bar .primary {
    height: 30px;
  }
</style>
