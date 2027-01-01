<script lang="ts">
  import Empty from "./Empty.svelte";
  import Icon from "./Icon.svelte";
  import Diff from "./Diff.svelte";
  import { api, type Status } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let {
    project,
    worktree,
    writer,
    status,
    tick,
    act,
    onopen,
    onerror,
  }: {
    project: string;
    worktree: string;
    /** The agent at work here: it writes the commit messages. */
    writer?: { agent: string; name: string };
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
  let writing = $state(false);
  /** What the user had typed before an agent replaced it. */
  let mine = $state("");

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

  async function write() {
    writing = true;
    try {
      const { text } = await api.commitMessage(project, worktree, chosen, writer?.agent);
      if (message.trim()) mine = message;
      message = text;
    } catch (e) {
      onerror(e);
    }
    writing = false;
  }

  async function commit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    if (await act(() => api.commit(worktree, message, chosen))) message = mine = "";
    busy = false;
  }
</script>

{#if status.changes.length}
  <div class="frame"><div class="changes">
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
                <span class="cut">{c.path.slice(c.path.lastIndexOf("/") + 1)}</span>
                <span class="cut dir">{c.path.slice(0, Math.max(0, c.path.lastIndexOf("/")))}</span>
              </span>
              <small class={c.kind}>{t(c.kind)}</small>
            </button>
          </li>
        {/each}
      </ul>
      <div class="write">
        <button type="button" class="quiet" disabled={writing || !chosen.length || !writer} title={writer && t("writeMessageWith", { name: writer.name })} onclick={write}
          ><Icon name="spark" />{t(writing ? "writingMessage" : "writeMessage")}</button
        >
        {#if mine && !writing}
          <button type="button" class="quiet" onclick={() => ([message, mine] = [mine, ""])}>{t("restoreMessage")}</button>
        {/if}
      </div>
      <textarea rows="4" placeholder={t("message")} aria-label={t("message")} bind:value={message}></textarea>
      <button class="primary" disabled={busy || writing || !message.trim() || !chosen.length}><Icon name="check" />{t("commit")}</button>
    </form>
    <div class="view">
      {#if open}
        {#if status.changes.some((c) => c.path === open && c.kind !== "deleted")}
          <button class="quiet edit" onclick={() => onopen(open)}><Icon name="edit" />{t("openFile")}</button>
        {/if}
        <Diff {patch} />
      {:else}<Empty icon="changes" text={t("pickFile")} />{/if}
    </div>
  </div></div>
{:else}
  <Empty icon="check" text={t("noChanges")} />
{/if}

<style>
  .frame {
    height: 100%;
    container-type: inline-size;
  }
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
    border-radius: 8px;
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
    align-items: baseline;
    gap: 7px;
  }
  .path .cut {
    min-width: 0;
  }
  .path .dir {
    flex-shrink: 1000;
    font-size: 12px;
    color: var(--muted);
  }
  small {
    flex: none;
    font-size: 12px;
    color: var(--sun);
  }
  .added,
  .untracked {
    color: var(--good);
  }
  .deleted,
  .conflict {
    color: var(--danger);
  }
  .write {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .write .quiet {
    flex: 1;
  }
  textarea {
    resize: vertical;
  }
  .view {
    min-width: 0;
    overflow-y: auto;
  }
  /* Too narrow for two columns: the list above, the text below. */
  @container (width < 560px) {
    .changes {
      grid-template: minmax(0, 3fr) minmax(0, 2fr) / 1fr;
    }
  }
</style>
