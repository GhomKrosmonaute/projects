<script lang="ts">
  import Diff from "./Diff.svelte";
  import { api, type CommitDetail } from "./lib/api";
  import { date } from "./lib/i18n.svelte";
  import type { Action } from "./lib/actions";

  let { repo, hash, actions, onerror }: { repo: string; hash: string; actions: Action[]; onerror: (e: unknown) => void } =
    $props();

  let detail = $state<CommitDetail | null>(null);
  const message = $derived(detail?.message.split("\n") ?? []);
  $effect(() => {
    api.commitDetail(repo, hash).then((d) => (detail = d), onerror);
  });
</script>

{#if detail}
  <header>
    <h2>{message[0]}</h2>
    {#if message.length > 1}<pre>{message.slice(1).join("\n").trim()}</pre>{/if}
    <p class="muted">{detail.author} &lt;{detail.email}&gt;, {date(detail.time)}, {detail.hash.slice(0, 10)}</p>
    <div class="actions">
      {#each actions as a}<button class="quiet" onclick={a.run}>{a.label}</button>{/each}
    </div>
  </header>
  <Diff patch={detail.patch} />
{/if}

<style>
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
