<script lang="ts">
  import Icon from "./Icon.svelte";
  import Diff from "./Diff.svelte";
  import { api, type CommitDetail } from "./lib/api";
  import { date, t } from "./lib/i18n.svelte";
  import type { Action, MenuAt } from "./lib/actions";

  let {
    repo,
    hash,
    from,
    title,
    actions,
    oncopy,
    onmenu,
    onerror,
  }: {
    repo: string;
    hash: string;
    /** Shows what changed since this commit, instead of the commit itself. */
    from?: string;
    title: string;
    actions: Action[];
    oncopy: (text: string) => void;
    onmenu: (menu: MenuAt) => void;
    onerror: (e: unknown) => void;
  } = $props();

  let compared = $state<string | null>(null);
  let detail = $state<CommitDetail | null>(null);
  const message = $derived(detail?.message.split("\n") ?? []);
  $effect(() => {
    if (from) api.compare(repo, from, hash).then((p) => (compared = p), onerror);
    else api.commitDetail(repo, hash).then((d) => (detail = d), onerror);
  });
  function open(e: MouseEvent) {
    e.stopPropagation();
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onmenu({ x: box.left, y: box.bottom + 4, items: actions });
  }
</script>

{#if compared !== null}
  <header><h2>{title}</h2></header>
  {#if compared}<Diff patch={compared} />{:else}<p class="muted same">{t("noDifference")}</p>{/if}
{:else if detail}
  <header>
    <h2>{message[0]}</h2>
    {#if message.length > 1}<pre>{message.slice(1).join("\n").trim()}</pre>{/if}
    <p class="muted">{detail.author} &lt;{detail.email}&gt;, {date(detail.time)},
      <button class="sha" title={t("copySha")} onclick={() => oncopy(detail!.hash)}>{detail.hash.slice(0, 10)}</button>
    </p>
    <div class="actions">
      {#each actions.filter((a) => a.main) as a}<button class="quiet" onclick={a.run}>{a.label}</button>{/each}
      <button class="quiet" aria-haspopup="menu" onclick={open}>{t("actions")}<Icon name="chevron" size={14} /></button>
    </div>
  </header>
  <Diff patch={detail.patch} />
{/if}

<style>
  .sha {
    padding: 2px 6px;
    font-family: var(--mono);
    font-size: 12px;
    background: var(--faint);
  }
  .sha:hover {
    background: var(--accent);
    color: var(--on-accent);
  }
  .same {
    padding: 0 16px;
  }
  header {
    padding: 16px;
    user-select: text;
  }
  h2 {
    margin: 0;
    font-size: 17px;
    color: var(--strong);
  }
  pre {
    margin: 8px 0 0;
    font: inherit;
    white-space: pre-wrap;
  }
  p {
    margin: 8px 0;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 12px;
  }
</style>
