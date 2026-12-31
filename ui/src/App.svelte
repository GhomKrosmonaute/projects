<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Confirm from "./Confirm.svelte";
  import Home from "./Home.svelte";
  import Project from "./Project.svelte";
  import Settings from "./Settings.svelte";
  import type { Question } from "./lib/actions";
  import { api, type Project as P, type SharedProject } from "./lib/api";
  import { chats } from "./lib/chats.svelte";
  import { docs } from "./lib/docs.svelte";
  import { setLanguage, t } from "./lib/i18n.svelte";

  let tabs = $state<P[]>([]);
  let active = $state<string | null>(null);
  let error = $state("");
  let question = $state.raw<Question | null>(null);
  // Not a path, so never a project.
  const SETTINGS = ":settings";

  const fail = (e: unknown) => (error = String(e));

  /** Tabs of another computer whose project is not on this one. */
  let absent = $state<SharedProject[]>([]);
  const ABSENT = ":remote:";
  api.tabs().then((list) => ([tabs, absent] = [list.projects, list.absent]), fail);

  let cloning = $state(false);
  async function cloneAbsent(p: SharedProject) {
    cloning = true;
    try {
      const dir = (await api.settings()).workspaces[0];
      if (!dir) return fail(t("cloneNeedsWorkspace"));
      const project = await api.cloneShared(p.remote, dir);
      absent = absent.filter((a) => a.remote !== p.remote);
      show(project);
    } catch (e) {
      fail(e);
    } finally {
      cloning = false;
    }
  }
  function dropAbsent(p: SharedProject) {
    absent = absent.filter((a) => a.remote !== p.remote);
    if (active === ABSENT + p.remote) active = null;
    api.closeSharedTab(p.remote).catch(fail);
  }
  api.settings().then((s) => setLanguage(s.language), fail);

  function show(project: P) {
    if (!tabs.some((p) => p.path === project.path)) tabs.push(project);
    active = project.path;
  }

  let update = $state.raw<{ version: string; install: boolean } | null>(null);
  let updating = $state(false);
  $effect(() => {
    // Offline or no release yet: not worth an error message.
    const check = () => api.checkUpdate().then((u) => (update = u), console.warn);
    check();
    const timer = setInterval(check, 6 * 3600_000);
    return () => clearInterval(timer);
  });
  function install() {
    const [working, unsaved] = [chats.working(), docs.dirty()];
    if (working || unsaved) ask(working && t("updateWorking"), unsaved, run, t("updateStop"));
    else run();
    function run() {
      updating = true;
      api.installUpdate().catch(fail).finally(() => (updating = false));
    }
  }

  getCurrentWindow()
    .onCloseRequested((e) => {
      if (!chats.working() && !docs.dirty()) return;
      e.preventDefault();
      ask(chats.working() && t("quitWorking"), docs.dirty(), () => getCurrentWindow().destroy().catch(fail));
    })
    .catch(fail);

  const ask = (working: string | false, unsaved: boolean, run: () => void, label = t(working ? "stopAndClose" : "closeUnsaved")) =>
    (question = {
      title: t(working ? "workingTitle" : "unsavedTitle"),
      text: [working, unsaved && t("unsavedText")].filter(Boolean).join(" "),
      answers: [{ label, kind: "danger-button", run }],
    });

  function close(path: string) {
    const [working, unsaved] = [chats.working(path), docs.dirty(path)];
    if (working || unsaved) ask(working && t("closeProjectWorking"), unsaved, () => drop(path));
    else drop(path);
  }
  function drop(path: string) {
    const i = tabs.findIndex((p) => p.path === path);
    tabs.splice(i, 1);
    if (active === path) active = tabs[Math.min(i, tabs.length - 1)]?.path ?? null;
    api.closeTab(path).catch(fail);
  }
</script>

<div class="app">
  <nav>
    <button class={["tab", active === null && "on"]} onclick={() => (active = null)}>{t("home")}</button>
    {#each tabs as p (p.path)}
      <div class={["tab", active === p.path && "on"]}>
        <button class="name cut" title={p.path} onclick={() => (active = p.path)}>{p.name}</button>
        <button class="x" title={t("close")} aria-label={`${t("close")} ${p.name}`} onclick={() => close(p.path)}>×</button>
      </div>
    {/each}
    {#each absent as p (p.remote)}
      <div class={["tab absent", active === ABSENT + p.remote && "on"]}>
        <button class="name cut" title={`${p.remote} (${t("notCloned")})`} onclick={() => (active = ABSENT + p.remote)}
          >{p.name}</button
        >
        <button class="x" title={t("close")} aria-label={`${t("close")} ${p.name}`} onclick={() => dropAbsent(p)}>×</button>
      </div>
    {/each}
    <button class={["tab end", active === SETTINGS && "on"]} onclick={() => (active = SETTINGS)}>{t("settings")}</button>
  </nav>
  {#if error}
    <p class="error" role="alert">
      <span>{error}</span>
      <button onclick={() => (error = "")}>{t("dismiss")}</button>
    </p>
  {/if}
  {#if update}
    <p class="update" role="status">
      <span>{t("updateReady", { version: update.version })}</span>
      <button class="primary" disabled={updating} onclick={update.install ? install : () => api.openReleases().catch(fail)}>
        {t(updating ? "updateLoading" : update.install ? "updateNow" : "openReleases")}
      </button>
      <button class="quiet" disabled={updating} onclick={() => (update = null)}>{t("later")}</button>
    </p>
  {/if}
  <!-- Views stay mounted: a hidden project keeps its terminals. -->
  <main hidden={active !== null}><Home onopen={show} onerror={fail} visible={active === null} /></main>
  {#if active === SETTINGS}<main><Settings projects={tabs} onerror={fail} /></main>{/if}
  {#each absent as p (p.remote)}
    {#if active === ABSENT + p.remote}
      <main class="elsewhere">
        <h1>{p.name}</h1>
        <p class="muted">{p.remote}</p>
        <p>{t("absentProject")}</p>
        <button class="primary" disabled={cloning} onclick={() => cloneAbsent(p)}>{t(cloning ? "cloning" : "clone")}</button>
      </main>
    {/if}
  {/each}
  {#each tabs as p (p.path)}
    <main hidden={active !== p.path}><Project project={p} visible={active === p.path} onerror={fail} /></main>
  {/each}
</div>
{#if question}
  <Confirm {question} onclose={() => (question = null)} />
{/if}

<style>
  .update {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 6px 14px;
    background: var(--line);
    color: var(--strong);
  }
  .update span {
    flex: 1;
  }
  .update .primary {
    padding: 5px 12px;
  }
  .app {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  nav {
    display: flex;
    gap: 4px;
    padding: 6px 8px;
    background: var(--rail);
  }
  .tab {
    display: flex;
    align-items: center;
    min-width: 90px;
    max-width: 220px;
    border-radius: 6px;
    color: var(--muted);
  }
  button.tab {
    flex: none;
    padding: 6px 14px;
  }
  .end {
    margin-left: auto;
  }
  .tab:hover {
    background: var(--side);
    color: var(--text);
  }
  .tab.on {
    background: var(--main);
    color: var(--strong);
  }
  .name {
    padding: 6px 4px 6px 14px;
  }
  .x {
    flex: none;
    width: 24px;
    height: 24px;
    margin-right: 4px;
    font-size: 16px;
    line-height: 1;
  }
  .x:hover {
    background: var(--hover);
  }
  main {
    flex: 1;
    min-height: 0;
  }
  .absent .name {
    font-style: italic;
  }
  .elsewhere {
    padding: 48px 24px;
    text-align: center;
  }
  .elsewhere h1 {
    margin: 0 0 4px;
    font-size: 20px;
    color: var(--strong);
  }
  .error {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin: 0;
    padding: 8px 16px;
    background: #4b2a2e;
    color: #ffd9db;
    user-select: text;
  }
</style>
