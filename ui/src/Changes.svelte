<script lang="ts">
  import Diff from "./Diff.svelte";
  import { api, type Status } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let {
    worktree,
    status,
    tick,
    act,
    onopen,
    onerror,
  }: {
    worktree: string;
    status: Status;
    /** Changes at each reading of the repository. */
    tick: number;
    act: (f: () => Promise<void>) => Promise<boolean>;
    onopen: (path: string) => void;
    onerror: (e: unknown) => void;
  } = $props();

  let skipped = $state<string[]>([]);
  let message = $state("");
  let file = $state<string | null>(null);
  let patch = $state("");
  let busy = $state(false);

  const chosen = $derived(status.changes.map((c) => c.path).filter((p) => !skipped.includes(p)));
  const open = $derived(status.changes.some((c) => c.path === file) ? file : null);

  // A file can change again without its status changing.
  $effect(() => {
    void tick;
    if (!open) return;
    let stale = false;
    api.diff(worktree, open).then((text) => stale || (patch = text), onerror);
    return () => (stale = true);
  });

  const toggle = (path: string) =>
    (skipped = skipped.includes(path) ? skipped.filter((p) => p !== path) : [...skipped, path]);

  async function commit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    if (await act(() => api.commit(worktree, message, chosen))) message = "";
    busy = false;
  }
</script>

{#if status.changes.length}
  <div class="changes">
    <form onsubmit={commit}>
      <label class="all">
        <input
          type="checkbox"
          checked={chosen.length === status.changes.length}
          indeterminate={chosen.length > 0 && chosen.length < status.changes.length}
          onchange={() => (skipped = chosen.length ? status.changes.map((c) => c.path) : [])}
        />
        {t("allFiles")} <span class="muted">{chosen.length}/{status.changes.length}</span>
      </label>
      <ul>
        {#each status.changes as c (c.path)}
          <li class={{ on: c.path === open }}>
            <input
              type="checkbox"
              aria-label={c.path}
              checked={!skipped.includes(c.path)}
              onchange={() => toggle(c.path)}
            />
            <button type="button" title={c.path} onclick={() => (file = c.path)}>
              <!-- The folder is cut first: the file name says more. -->
              <span class="path">
                <span class="cut dir">{c.path.slice(0, c.path.lastIndexOf("/") + 1)}</span>
                <span class="cut">{c.path.slice(c.path.lastIndexOf("/") + 1)}</span>
              </span>
              <small class={c.kind}>{t(c.kind)}</small>
            </button>
          </li>
        {/each}
      </ul>
      <textarea rows="3" placeholder={t("message")} aria-label={t("message")} bind:value={message}></textarea>
      <button class="primary" disabled={busy || !message.trim() || !chosen.length}>{t("commit")}</button>
    </form>
    <div class="view">
      {#if open}
        {#if status.changes.some((c) => c.path === open && c.kind !== "deleted")}
          <button class="quiet edit" onclick={() => onopen(open)}>{t("openFile")}</button>
        {/if}
        <Diff {patch} />
      {:else}<p class="muted">{t("pickFile")}</p>{/if}
    </div>
  </div>
{:else}
  <p class="muted none">{t("noChanges")}</p>
{/if}

<style>
  .edit {
    margin: 8px 8px 0;
  }
  .changes {
    height: 100%;
    display: grid;
    grid-template-columns: minmax(200px, 280px) 1fr;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    padding: 12px;
    border-right: 1px solid var(--rail);
  }
  .all {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px;
  }
  input[type="checkbox"] {
    flex: none;
    margin: 0;
    padding: 0;
    accent-color: var(--accent);
  }
  ul {
    flex: 1;
    overflow-y: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-left: 8px;
    border-radius: 4px;
  }
  li:hover {
    background: var(--hover);
  }
  li.on {
    background: var(--line);
  }
  li button {
    flex: 1;
    min-width: 0;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 5px 8px 5px 4px;
  }
  .path {
    min-width: 0;
    display: flex;
  }
  .path .cut {
    min-width: 0;
  }
  .path .dir {
    flex-shrink: 1000;
    color: var(--muted);
  }
  small {
    flex: none;
    color: var(--muted);
  }
  .added,
  .untracked {
    color: #7bd89f;
  }
  .deleted,
  .conflict {
    color: var(--danger);
  }
  textarea {
    resize: vertical;
  }
  .view {
    min-width: 0;
    overflow-y: auto;
  }
  .view p,
  .none {
    margin: 0;
    padding: 16px;
  }
</style>
