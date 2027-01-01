<script lang="ts">
  import Icon from "./Icon.svelte";
  import { untrack } from "svelte";
  import { api, type FileEntry, type Found } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let {
    worktree,
    current,
    visible,
    tick,
    onopen,
    onerror,
  }: {
    worktree: string;
    /** Path of the file on screen. */
    current: string;
    visible: boolean;
    tick: number;
    onopen: (path: string, line?: number) => void;
    onerror: (e: unknown) => void;
  } = $props();

  interface Row extends FileEntry {
    path: string;
    depth: number;
  }

  let opened = $state<string[]>([]);
  let content = $state.raw<Record<string, FileEntry[]>>({});
  let query = $state("");
  let found = $state.raw<Found | null>(null);
  let failed = "";

  const rows = $derived.by(() => {
    const list: Row[] = [];
    const add = (dir: string, depth: number) => {
      for (const e of content[dir] ?? []) {
        const path = dir ? `${dir}/${e.name}` : e.name;
        list.push({ ...e, path, depth });
        if (e.dir && opened.includes(path)) add(path, depth + 1);
      }
    };
    add("", 0);
    return list;
  });

  $effect(() => {
    void tick;
    if (!visible) return;
    const dirs = ["", ...opened];
    let stale = false;
    api.listDirs(worktree, dirs).then(
      (lists) => {
        if (stale) return;
        failed = "";
        const next = Object.fromEntries(dirs.map((d, i) => [d, lists[i]]));
        if (JSON.stringify(next) !== JSON.stringify(untrack(() => content))) content = next;
      },
      (e) => {
        if (!stale && String(e) !== failed) onerror(e);
        failed = String(e);
      },
    );
    return () => (stale = true);
  });

  $effect(() => {
    const text = query.trim();
    if (!text) return void (found = null);
    let stale = false;
    const timer = setTimeout(() => api.searchFiles(worktree, text).then((f) => stale || (found = f), onerror), 250);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  const toggle = (path: string) =>
    (opened = opened.includes(path) ? opened.filter((p) => p !== path) : [...opened, path]);
</script>

<div class="files">
  <input type="search" placeholder={t("searchFiles")} aria-label={t("searchFiles")} bind:value={query} />
  <div class="list">
    {#if found}
      {#each found.files as path (path)}
        <button class={["found", path === current && "on"]} title={path} onclick={() => onopen(path)}>
          <span class="cut">{path.slice(path.lastIndexOf("/") + 1)}</span>
          <small class="cut">{path.slice(0, Math.max(0, path.lastIndexOf("/")))}</small>
        </button>
      {/each}
      {#if found.hits.length}<h3>{t("inFiles")}</h3>{/if}
      {#each found.hits as h}
        <button class="found" title={`${h.path}:${h.line}`} onclick={() => onopen(h.path, h.line)}>
          <span class="cut code">{h.text}</span>
          <small class="cut">{h.path}:{h.line}</small>
        </button>
      {/each}
      {#if !found.files.length && !found.hits.length}<p class="muted">{t("nothingFound")}</p>{/if}
    {:else}
      {#each rows as r (r.path)}
        <button
          class={["row", r.ignored && "ignored", r.path === current && "on"]}
          style:padding-left={`${8 + r.depth * 14}px`}
          title={r.path}
          aria-expanded={r.dir ? opened.includes(r.path) : undefined}
          onclick={() => (r.dir ? toggle(r.path) : onopen(r.path))}
        >
          <i class={{ dir: r.dir, open: opened.includes(r.path) }}></i>
          <Icon name={r.dir ? "folder" : "file"} size={15} />
          <span class="cut">{r.name}</span>
        </button>
      {/each}
    {/if}
  </div>
</div>

<style>
  .files {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  input {
    margin: 8px;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 8px 8px;
  }
  button {
    width: 100%;
    padding: 4px 8px;
    text-align: left;
  }
  button:hover {
    background: var(--hover);
  }
  button.on {
    background: var(--line);
    color: var(--strong);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .row > :global(svg) {
    color: var(--soft);
  }
  .row[aria-expanded] > :global(svg) {
    color: var(--sun);
  }
  .ignored {
    color: var(--muted);
    opacity: 0.75;
  }
  i {
    flex: none;
    width: 8px;
    height: 8px;
  }
  .dir::before {
    content: "";
    display: block;
    width: 5px;
    height: 5px;
    border: solid var(--muted);
    border-width: 0 1.5px 1.5px 0;
    transform: rotate(-45deg);
  }
  .dir.open::before {
    transform: rotate(45deg);
  }
  .found > * {
    display: block;
  }
  small {
    color: var(--muted);
  }
  .code {
    font-family: var(--mono);
    font-size: 12px;
  }
  h3 {
    margin: 12px 8px 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  p {
    padding: 0 8px;
  }
</style>
