<script lang="ts">
  import Avatar from "./Avatar.svelte";
  import Empty from "./Empty.svelte";
  import Icon from "./Icon.svelte";
  import { api, type Account, type Home, type Project, type Repo, type SharedProject } from "./lib/api";
  import { t } from "./lib/i18n.svelte";
  import { colorOf } from "./lib/looks.svelte";

  let { onopen, onerror, visible }: { onopen: (p: Project) => void; onerror: (e: unknown) => void; visible: boolean } =
    $props();

  let home = $state<Home>({ opened: [], workspace: [], workspaces: [], absent: [] });
  let account = $state<Account | null>(null);
  let query = $state("");
  let cloning = $state<string[]>([]);

  let ready = $state(false);
  const refresh = () => api.home().then((h) => ((home = h), (ready = true)), onerror);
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

{#snippet forgetButton(p: Project)}
  <button class="icon forget" title={t("forget")} aria-label={`${t("forget")} : ${p.name}`} onclick={() => forget(p.path)}
    ><Icon name="close" size={14} /></button
  >
{/snippet}

<div class="home">
  <h1>{t("homeTitle")}</h1>
  <header>
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" placeholder={t("search")} aria-label={t("search")} bind:value={query} autofocus />
    <button class="primary" onclick={openFolder}><Icon name="folder" />{t("openFolder")}</button>
  </header>

  {#if opened.length || absent.length}
    <h2>{t("opened")}</h2>
    <ul class="cards">
      {#each opened as p (p.path)}
        <li style:--tint={colorOf(p.name)}>
          <button class="card" title={p.path} onclick={() => open(p.path)}>
            <Avatar name={p.name} size={44} />
            <span class="what">
              <span class="name cut">{p.name}</span>
              {#if p.branch}<span class="with-icon muted"><Icon name="branch" size={13} /><span class="cut">{p.branch}</span></span>{/if}
            </span>
          </button>
          {@render forgetButton(p)}
        </li>
      {/each}
      {#each absent as p (p.remote)}
        <li style:--tint={colorOf(p.name)}>
          <button class="card away" title={p.remote} disabled={cloning.includes(p.remote)} onclick={() => cloneShared(p)}>
            <Avatar name={p.name} size={44} />
            <span class="what">
              <span class="name cut">{p.name}</span>
              <span class="muted">{t("notCloned")}</span>
              <span class="action">{cloning.includes(p.remote) ? t("cloning") : t("clone")}</span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if home.workspaces.length}
    <h2>{t("workspace")}</h2>
    <div class="folders">
      {#each home.workspaces as dir (dir)}
        <span class="folder">
          <Icon name="folder" size={14} />
          {dir}
          <button
            class="icon"
            title={t("removeWorkspace")}
            aria-label={`${t("removeWorkspace")} : ${dir}`}
            onclick={() => setWorkspaces(home.workspaces.filter((w) => w !== dir))}><Icon name="close" size={12} /></button
          >
        </span>
      {/each}
      <button class="link" onclick={addWorkspace}><Icon name="plus" size={14} />{t("addWorkspace")}</button>
    </div>
    <ul>
      {#each workspace as p (p.path)}
        <li>
          <button class="row" onclick={() => open(p.path)}>
            <Avatar name={p.name} />
            <span class="name cut">{p.name}</span>
            <span class="muted cut">{p.path}</span>
            {#if p.branch}<span class="with-icon muted"><Icon name="branch" size={13} /><span class="cut">{p.branch}</span></span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {:else if ready}
    <div class="welcome">
      <Empty text={t("noWorkspace")}>
        <button class="primary" onclick={addWorkspace}><Icon name="plus" />{t("addWorkspace")}</button>
      </Empty>
    </div>
  {/if}

  <h2>
    GitHub
    {#if account?.state === "connected" && account.own}<button class="link" onclick={logout}>{t("ghLogout")}</button>{/if}
  </h2>
  {#if !account}
    <p class="muted">{t("loading")}</p>
  {:else if code}
    <div class="login">
      <span>{t("ghCode")}</span>
      <strong>{code}</strong>
      <button class="primary" onclick={openGithub}>{t("ghOpen")}</button>
      <button class="quiet" onclick={cancelLogin}>{t("cancel")}</button>
      <small class="muted" role="status">{t("ghWaiting")}</small>
    </div>
  {:else if account.state === "logged_out"}
    <div class="login">
      <span class="grow">{t("ghLoggedOut")}</span>
      <button class="quiet" disabled={asking} onclick={login}>{t("ghLogin")}</button>
    </div>
  {/if}
  <ul>
    {#each repos as r (r.full_name)}
      <li>
        <button class="row" disabled={cloning.includes(r.full_name)} onclick={() => clone(r)}>
          <Avatar name={r.full_name.split("/")[1] ?? r.full_name} />
          <span class="name cut">{r.full_name}</span>
          <span class="muted cut">{r.description ?? ""}</span>
          <span class="end">
            {#if r.private}<span class="with-icon muted"><Icon name="lock" size={13} />{t("private")}</span>{/if}
            <span class="action">{cloning.includes(r.full_name) ? t("cloning") : t("clone")}</span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
  {#if query && !opened.length && !workspace.length && !repos.length}<p class="muted">{t("noMatch")}</p>{/if}
</div>

<style>
  .home {
    height: 100%;
    overflow-y: auto;
    padding: 36px max(24px, calc(50% - 480px)) 40px;
  }
  h1 {
    margin: 0 0 18px;
    font-size: 28px;
    font-weight: 700;
    letter-spacing: -0.01em;
    color: var(--strong);
  }
  header {
    display: flex;
    gap: 10px;
  }
  header > * {
    height: 42px;
    border-radius: 12px;
  }
  input {
    flex: 1;
    min-width: 0;
    padding-inline: 16px;
  }
  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 28px;
    margin: 30px 0 8px;
    font-size: 16px;
    font-weight: 600;
    color: var(--strong);
  }
  p {
    margin: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    position: relative;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
    gap: 12px;
  }
  .card {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 16px;
    border-radius: 16px;
    background: color-mix(in srgb, var(--tint) 17%, var(--side));
    text-align: left;
  }
  .card:hover:not(:disabled) {
    background: color-mix(in srgb, var(--tint) 28%, var(--side));
  }
  .away {
    background: none;
    box-shadow: inset 0 0 0 2px var(--line);
  }
  .what {
    min-width: 0;
    flex: 1;
    display: grid;
    gap: 2px;
  }
  .card .name {
    font-size: 16px;
  }
  .card .muted {
    color: var(--text);
  }
  .row {
    display: grid;
    grid-template-columns: auto minmax(120px, 290px) minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    padding: 7px 12px;
    margin-inline: -12px;
    width: calc(100% + 24px);
    border-radius: 10px;
    text-align: left;
  }
  .row:hover:not(:disabled) {
    background: var(--hover);
  }
  .name {
    color: var(--strong);
    font-weight: 500;
  }
  .with-icon {
    min-width: 0;
    max-width: 260px;
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .end {
    display: flex;
    gap: 16px;
  }
  .action {
    color: var(--soft);
    font-weight: 500;
  }
  .forget {
    position: absolute;
    right: 8px;
    top: 8px;
    opacity: 0;
  }
  li:hover .forget,
  .forget:focus-visible {
    opacity: 1;
  }
  .folders {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 4px 0 10px;
    border-radius: 8px;
    background: var(--side);
  }
  .folder .icon {
    width: 22px;
    height: 22px;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    color: var(--soft);
    font-size: 14px;
    font-weight: 500;
  }
  .link:hover {
    background: var(--hover);
  }
  h2 .link {
    margin-right: -10px;
  }
  .welcome {
    margin-top: 28px;
    padding: 20px 0;
    border-radius: 20px;
    background: var(--side);
  }
  .login {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 14px;
    padding: 16px 20px;
    border-radius: 16px;
    background: var(--side);
  }
  .login strong {
    font: 600 22px var(--mono);
    letter-spacing: 2px;
    color: var(--sun);
    user-select: text;
  }
  .login small {
    flex-basis: 100%;
  }
  .grow {
    flex: 1;
  }
</style>
