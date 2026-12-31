<script lang="ts">
  import { api, type Account, type Home, type Project, type Repo, type SharedProject } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let { onopen, onerror, visible }: { onopen: (p: Project) => void; onerror: (e: unknown) => void; visible: boolean } =
    $props();

  let home = $state<Home>({ opened: [], workspace: [], workspaces: [], absent: [] });
  let account = $state<Account | null>(null);
  let query = $state("");
  let cloning = $state<string[]>([]);

  const refresh = () => api.home().then((h) => (home = h), onerror);
  function loadGithub() {
    account = null;
    api.github().then((a) => (account = a), (e) => {
      account = { state: "connected", repos: [], own: false };
      onerror(e);
    });
  }
  let code = $state("");
  let asking = $state(false);
  async function login() {
    asking = true;
    try {
      const mine = (code = await api.githubLogin());
      // A cancelled login also ends in error: only the one on screen matters.
      await api.githubWait().then(loadGithub, (e) => code === mine && onerror(e));
      if (code === mine) code = "";
    } catch (e) {
      onerror(e);
    } finally {
      asking = false;
    }
  }
  function openGithub() {
    navigator.clipboard.writeText(code).catch(() => {});
    api.githubOpen().catch(onerror);
  }
  function cancelLogin() {
    code = "";
    api.githubCancel().catch(onerror);
  }
  const logout = () => api.githubLogout().then(loadGithub, onerror);
  loadGithub();
  // Coming back to Home shows what changed on disk meanwhile.
  $effect(() => {
    if (visible) refresh();
  });

  const matches = (...texts: (string | null)[]) => {
    const words = query.toLowerCase().split(/\s+/);
    const text = texts.join(" ").toLowerCase();
    return words.every((w) => text.includes(w));
  };
  const local = $derived(new Set([...home.opened, ...home.workspace].map((p) => p.remote)));
  const opened = $derived(home.opened.filter((p) => matches(p.name, p.path)));
  const absent = $derived(home.absent.filter((p) => matches(p.name, p.remote)));
  const workspace = $derived(home.workspace.filter((p) => matches(p.name, p.path)));
  const repos = $derived(
    account?.state === "connected"
      ? account.repos.filter((r) => !local.has(r.remote) && matches(r.full_name, r.description))
      : [],
  );

  const open = (path: string) => api.openProject(path).then(onopen).catch(onerror);

  async function openFolder() {
    const path = await api.pickDirectory();
    if (path) open(path);
  }
  async function setWorkspaces(list: string[]) {
    await api.setWorkspaces(list).catch(onerror);
    refresh();
  }
  async function addWorkspace() {
    const path = await api.pickDirectory();
    if (path && !home.workspaces.includes(path)) setWorkspaces([...home.workspaces, path]);
  }
  async function cloneInto(name: string, run: (dir: string) => Promise<Project>) {
    const dir = home.workspaces[0];
    if (!dir) return onerror(t("cloneNeedsWorkspace"));
    cloning.push(name);
    try {
      onopen(await run(dir));
      refresh();
    } catch (e) {
      onerror(e);
    } finally {
      cloning = cloning.filter((n) => n !== name);
    }
  }
  const clone = (repo: Repo) => cloneInto(repo.full_name, (dir) => api.clone(repo.full_name, dir));
  const cloneShared = (p: SharedProject) => cloneInto(p.remote, (dir) => api.cloneShared(p.remote, dir));
  async function forget(path: string) {
    await api.forget(path).catch(onerror);
    refresh();
  }
</script>

{#snippet row(p: Project, removable: boolean)}
  <li>
    <button class="row" onclick={() => open(p.path)}>
      <span class="name cut">{p.name}</span>
      <span class="muted cut">{p.path}</span>
      <span class="branch muted cut">{p.branch ?? ""}</span>
    </button>
    {#if removable}
      <button class="side" title={t("forget")} aria-label={`${t("forget")} : ${p.name}`} onclick={() => forget(p.path)}
        >×</button
      >
    {/if}
  </li>
{/snippet}

<div class="home">
  <header>
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" placeholder={t("search")} aria-label={t("search")} bind:value={query} autofocus />
    <button class="primary" onclick={openFolder}>{t("openFolder")}</button>
  </header>

  {#if opened.length || absent.length}
    <h2>{t("opened")}</h2>
    <ul>
      {#each opened as p (p.path)}{@render row(p, true)}{/each}
      {#each absent as p (p.remote)}
        <li>
          <button class="row" disabled={cloning.includes(p.remote)} onclick={() => cloneShared(p)}>
            <span class="name cut">{p.name}</span>
            <span class="muted cut">{p.remote}</span>
            <span class="branch muted">{t("notCloned")}</span>
            <span class="action">{cloning.includes(p.remote) ? t("cloning") : t("clone")}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <h2>{t("workspace")}</h2>
  <div class="folders">
    {#each home.workspaces as dir (dir)}
      <span class="folder">
        {dir}
        <button
          title={t("removeWorkspace")}
          aria-label={`${t("removeWorkspace")} : ${dir}`}
          onclick={() => setWorkspaces(home.workspaces.filter((w) => w !== dir))}>×</button
        >
      </span>
    {/each}
    <button class="link" onclick={addWorkspace}>{t("addWorkspace")}</button>
  </div>
  {#if !home.workspaces.length}<p class="muted">{t("noWorkspace")}</p>{/if}
  <ul>
    {#each workspace as p (p.path)}{@render row(p, false)}{/each}
  </ul>

  <h2>GitHub</h2>
  {#if !account}
    <p class="muted">{t("loading")}</p>
  {:else if code}
    <div class="login">
      <span>{t("ghCode")}</span>
      <strong>{code}</strong>
      <button class="primary" onclick={openGithub}>{t("ghOpen")}</button>
      <button class="link" onclick={cancelLogin}>{t("cancel")}</button>
      <small class="muted" role="status">{t("ghWaiting")}</small>
    </div>
  {:else if account.state === "logged_out"}
    <p class="muted">
      {t("ghLoggedOut")}
      <button class="link" disabled={asking} onclick={login}>{t("ghLogin")}</button>
    </p>
  {:else if account.own}
    <p><button class="link" onclick={logout}>{t("ghLogout")}</button></p>
  {/if}
  <ul>
    {#each repos as r (r.full_name)}
      <li>
        <button class="row" disabled={cloning.includes(r.full_name)} onclick={() => clone(r)}>
          <span class="name cut">{r.full_name}</span>
          <span class="muted cut">{r.description ?? ""}</span>
          <span class="branch muted">{r.private ? t("private") : ""}</span>
          <span class="action">{cloning.includes(r.full_name) ? t("cloning") : t("clone")}</span>
        </button>
      </li>
    {/each}
  </ul>
  {#if query && !opened.length && !workspace.length && !repos.length}<p class="muted">{t("noMatch")}</p>{/if}
</div>

<style>
  .login {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding: 8px 0;
  }
  .login strong {
    font: 600 20px var(--mono);
    letter-spacing: 2px;
    color: var(--strong);
    user-select: text;
  }
  .login small {
    flex-basis: 100%;
  }
  .home {
    height: 100%;
    overflow-y: auto;
    padding: 24px max(24px, calc(50% - 480px));
  }
  header {
    display: flex;
    gap: 12px;
  }
  input {
    flex: 1;
    min-width: 0;
    padding: 9px 12px;
    border: 0;
    border-radius: 6px;
    background: var(--rail);
  }
  h2 {
    margin: 28px 0 8px;
    font-size: 15px;
    font-weight: 600;
    color: var(--strong);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    position: relative;
  }
  .row {
    width: 100%;
    display: grid;
    grid-template-columns: minmax(140px, 260px) 1fr minmax(0, 160px) auto;
    align-items: baseline;
    gap: 16px;
    padding: 8px 40px 8px 12px;
    text-align: left;
  }
  .row:hover:not(:disabled) {
    background: var(--hover);
  }
  .name {
    color: var(--strong);
    font-weight: 500;
  }
  .branch {
    text-align: right;
  }
  .action {
    color: #a9b1ff;
  }
  .side {
    position: absolute;
    right: 8px;
    top: 6px;
    width: 24px;
    height: 24px;
    color: var(--muted);
    opacity: 0;
  }
  li:hover .side,
  .side:focus-visible {
    opacity: 1;
  }
  .side:hover {
    background: var(--rail);
  }
  .folders {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 8px;
  }
  .folder {
    padding: 3px 4px 3px 10px;
    border-radius: 4px;
    background: var(--side);
  }
  .link {
    padding: 3px 6px;
    color: #a9b1ff;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
