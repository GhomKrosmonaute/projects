<script lang="ts">
  import type { Question } from "./lib/actions";
  import type { HistoryOp, Progress, Status } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let {
    progress,
    status,
    run,
    ask,
    onopen,
  }: {
    progress: Progress | null;
    status: Status;
    run: (op: HistoryOp) => Promise<boolean>;
    ask: (q: Question) => void;
    onopen: (path: string) => void;
  } = $props();

  let busy = $state(false);
  const files = $derived(status.changes.filter((c) => c.kind === "conflict"));
  async function go(op: HistoryOp) {
    busy = true;
    await run(op);
    busy = false;
  }
  const abort = () =>
    ask({
      title: t("abortTitle"),
      text: t("abortText"),
      answers: [{ label: t("abort"), kind: "danger-button", run: () => go({ op: "abort" }) }],
    });
</script>

<section aria-label={t("conflicts")}>
  <div class="row">
    <strong>{progress ? t(`in-${progress}`) : t("conflicts")}</strong>
    <span class="state">{files.length ? t("conflictsLeft", { count: String(files.length) }) : progress ? t("conflictsNone") : ""}</span>
    {#if progress}
      <button class="quiet" disabled={busy} onclick={abort}>{t("abort")}</button>
      {#if progress !== "merge"}<button class="quiet" disabled={busy} onclick={() => go({ op: "skip" })}>{t("skip")}</button>{/if}
      <button class="primary" disabled={busy || files.length > 0} onclick={() => go({ op: "continue" })}>{t("continue")}</button>
    {/if}
  </div>
  {#if files.length}
    <ul>
      {#each files as f (f.path)}
        <li>
          <button class="path cut" title={`${t("edit")} ${f.path}`} onclick={() => onopen(f.path)}>{f.path}</button>
          <button class="quiet" disabled={busy} title={t("keepCurrentHelp")} onclick={() => go({ op: "resolve", path: f.path, with: "current" })}>{t("keepCurrent")}</button>
          <button class="quiet" disabled={busy} title={t("keepIncomingHelp")} onclick={() => go({ op: "resolve", path: f.path, with: "incoming" })}>{t("keepIncoming")}</button>
          <button class="quiet" disabled={busy} title={t("resolvedHelp")} onclick={() => go({ op: "resolve", path: f.path, with: "edited" })}>{t("resolved")}</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  section {
    flex: none;
    max-height: 40%;
    overflow-y: auto;
    padding: 10px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--side-bg);
  }
  .row,
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  strong {
    color: var(--sun);
  }
  .state {
    flex: 1 1 120px;
  }
  ul {
    display: grid;
    gap: 6px;
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }
  .path {
    flex: 1 1 160px;
    min-width: 0;
    padding: 6px 8px;
    text-align: left;
  }
  .path:hover {
    background: var(--hover);
  }
  li .quiet {
    height: 28px;
    padding: 0 10px;
  }
</style>
