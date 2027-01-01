<script lang="ts">
  import Empty from "./Empty.svelte";
  import type { Commit, Worktree } from "./lib/api";
  import type { Action } from "./lib/actions";
  import { ago, date, t } from "./lib/i18n.svelte";

  let {
    commits,
    worktrees,
    current,
    more,
    actions,
    onopen,
    onmore,
  }: {
    commits: Commit[];
    worktrees: Worktree[];
    current: string;
    more: boolean;
    actions: (c: Commit) => Action[];
    onopen: (c: Commit) => void;
    onmore: () => void;
  } = $props();

  const W = 14;
  const H = 30;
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

  let menu = $state<{ x: number; y: number; items: Action[] } | null>(null);
  function openMenu(e: MouseEvent, c: Commit) {
    e.preventDefault();
    const items = actions(c);
    // From the keyboard, there is no pointer position.
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: Math.min(e.clientX || box.left, innerWidth - 332),
      y: Math.min(e.clientY || box.bottom, innerHeight - items.length * 34 - 16),
      items,
    };
  }
  const focusFirst = (node: HTMLElement) => node.querySelector("button")?.focus();
</script>

<svelte:window
  onclick={() => (menu = null)}
  onblur={() => (menu = null)}
  onkeydown={(e) => e.key === "Escape" && (menu = null)}
/>

<div class="graph" onscroll={() => (menu = null)}>
  {#each commits as c (c.hash)}
    <button
      class="commit"
      style:height={`${H}px`}
      title={`${c.subject}\n${c.author}, ${date(c.time)}`}
      onclick={() => onopen(c)}
      oncontextmenu={(e) => openMenu(e, c)}
    >
      <svg {width} height={H} aria-hidden="true">
        {#each c.through as l}<path d={`M${x(l)} 0V${H}`} stroke={color(l)} />{/each}
        {#each c.up as l}<path d={curve(x(l), 0, x(c.lane), H / 2)} stroke={color(l)} />{/each}
        {#each c.down as l}<path d={curve(x(c.lane), H / 2, x(l), H)} stroke={color(l)} />{/each}
        {#if heads.has(c.hash)}<circle class="here" cx={x(c.lane)} cy={H / 2} r="7" stroke={color(c.lane)} />{/if}
        <circle cx={x(c.lane)} cy={H / 2} r="4" fill={c.hash === head ? "#fff" : color(c.lane)} />
      </svg>
      {#each c.refs.slice(0, 3) as r}
        <span class={["ref", "cut", r.kind, r.name.length < 9 && "short", r.kind === "branch" && checkedOut.has(r.name) && "out"]}>{r.name}</span>
      {/each}
      {#if c.refs.length > 3}<span class="ref">+{c.refs.length - 3}</span>{/if}
      <span class="subject cut">{c.subject}</span>
      <small>{ago(c.time)}</small>
    </button>
  {:else}
    <Empty icon="commit" text={t("noCommits")} />
  {/each}
  {#if more}<button class="quiet more" onclick={onmore}>{t("more")}</button>{/if}
</div>

{#if menu}
  <div class="menu" role="menu" style:left={`${menu.x}px`} style:top={`${menu.y}px`} {@attach focusFirst}>
    {#each menu.items as a}<button class="cut" role="menuitem" onclick={a.run}>{a.label}</button>{/each}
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
    color: var(--ink);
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
  .menu {
    position: fixed;
    z-index: 1;
    width: max-content;
    min-width: 220px;
    max-width: 320px;
    padding: 6px;
    border-radius: 12px;
    background: var(--rail);
    box-shadow: 0 8px 28px #0009;
  }
  .menu button {
    display: block;
    width: 100%;
    padding: 7px 10px;
    text-align: left;
  }
  .menu button:hover,
  .menu button:focus {
    background: var(--accent);
    color: #fff;
  }
</style>
