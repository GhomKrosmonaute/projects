<script lang="ts">
  import { api, type Project } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let {
    project,
    base: start,
    branches,
    act,
    onclose,
  }: {
    project: Project;
    base: string;
    branches: string[];
    act: (f: () => Promise<void>) => Promise<boolean>;
    onclose: (created?: string) => void;
  } = $props();

  let branch = $state("");
  // svelte-ignore state_referenced_locally
  let base = $state(start);
  let typed = $state<string | null>(null);
  let busy = $state(false);

  const dest = $derived(typed ?? `${project.path}.worktrees/${branch.trim()}`);
  const bases = $derived([...new Set([start, ...branches])]);
  const label = (base: string) => (/^[0-9a-f]{40}$/.test(base) ? base.slice(0, 10) : base);
  const show = (node: HTMLDialogElement) => node.showModal();
  // The branch is at the end of the path: keep it in sight.
  const showEnd = (node: HTMLInputElement) => {
    void dest;
    if (typed === null) node.scrollLeft = node.scrollWidth;
  };

  async function create(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    if (await act(() => api.addWorktree(project.path, dest, branch.trim(), base))) onclose(branch.trim());
    busy = false;
  }
</script>

<dialog {@attach show} onclose={() => onclose()} aria-label={t("newWorktree")}>
  <form onsubmit={create}>
    <h2>{t("newWorktree")}</h2>
    <label>{t("branch")}<input bind:value={branch} required spellcheck="false" /></label>
    <label>
      {t("from")}
      <!-- An existing branch is checked out as it is. -->
      <select bind:value={base} disabled={branches.includes(branch.trim())}>
        {#each bases as b}<option value={b}>{label(b)}</option>{/each}
      </select>
    </label>
    <label>
      {t("folder")}
      <input {@attach showEnd} value={dest} oninput={(e) => (typed = e.currentTarget.value)} required spellcheck="false" />
    </label>
    <footer>
      <button type="button" class="quiet" onclick={() => onclose()}>{t("cancel")}</button>
      <button class="primary" disabled={busy || !branch.trim()}>{t("create")}</button>
    </footer>
  </form>
</dialog>

<style>
  label {
    display: grid;
    gap: 6px;
    margin-top: 12px;
  }
</style>
