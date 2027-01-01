<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Confirm from "./Confirm.svelte";
  import Computer from "./Computer.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import Home from "./Home.svelte";
  import Project from "./Project.svelte";
  import Settings from "./Settings.svelte";
  import type { Question } from "./lib/actions";
  import { api, type Project as P, type SharedProject } from "./lib/api";
  import { chats } from "./lib/chats.svelte";
  import { docs } from "./lib/docs.svelte";
  import { setLanguage, t } from "./lib/i18n.svelte";
  import { updates } from "./lib/updates.svelte";
  import UpdateButton from "./UpdateButton.svelte";
  import { looks } from "./lib/looks.svelte";
  import { theme } from "./lib/theme.svelte";
  import { models } from "./lib/models.svelte";

  let tabs = $state<P[]>([]);
  let active = $state<string | null>(null);
  let error = $state("");
  let question = $state.raw<Question | null>(null);
  // Not a path, so never a project.
  const SETTINGS = ":settings";
  const COMPUTER = ":computer";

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
  theme.start(fail);
  api.settings().then((s) => setLanguage(s.language), fail);
  api.agents().then((l) => (looks.learn(l.agents), models.learn(l.agents)), fail);

  function show(project: P) {
    if (!tabs.some((p) => p.path === project.path)) tabs.push(project);
    active = project.path;
  }

  $effect(() => {
    // Offline or no release yet: not worth an error message.
    const check = () => updates.check().catch(console.warn);
    check();
    const timer = setInterval(check, 6 * 3600_000);
    return () => clearInterval(timer);
  });
  function install() {
    const [working, unsaved] = [chats.working(), docs.dirty()];
    const run = () => void updates.install().catch(fail);
    if (working || unsaved) ask(working && t("updateWorking"), unsaved, run, t("updateStop"));
    else run();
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
    <button class={["tab", active === null && "on"]} onclick={() => (active = null)}><Icon name="home" />{t("home")}</button>
    <button class={["tab", active === COMPUTER && "on"]} title={t("computerHelp")} onclick={() => (active = COMPUTER)}><Icon name="terminal" />{t("computer")}</button>
    {#each tabs as p (p.path)}
      <div class={["tab", active === p.path && "on"]}>
        <button class="name" title={p.path} onclick={() => (active = p.path)}>
          <Avatar name={p.name} size={20} /><span class="cut">{p.name}</span>
        </button>
        <button class="icon" title={t("close")} aria-label={`${t("close")} ${p.name}`} onclick={() => close(p.path)}><Icon name="close" size={14} /></button>
      </div>
    {/each}
    {#each absent as p (p.remote)}
      <div class={["tab absent", active === ABSENT + p.remote && "on"]}>
        <button class="name" title={`${p.remote} (${t("notCloned")})`} onclick={() => (active = ABSENT + p.remote)}
          ><Avatar name={p.name} size={20} /><span class="cut">{p.name}</span></button
        >
        <button class="icon" title={t("close")} aria-label={`${t("close")} ${p.name}`} onclick={() => dropAbsent(p)}><Icon name="close" size={14} /></button>
      </div>
    {/each}
    <button class={["tab end", active === SETTINGS && "on"]} onclick={() => (active = SETTINGS)}><Icon name="settings" />{t("settings")}</button>
  </nav>
  {#if error}
    <p class="error" role="alert">
      <span>{error}</span>
      <button class="quiet" onclick={() => (error = "")}>{t("dismiss")}</button>
    </p>
  {/if}
  {#if updates.announced}
    <p class="update" role="status">
      <span>{t("updateReady", { version: updates.announced })}</span>
      <UpdateButton oninstall={install} />
      <button class="quiet" disabled={updates.progress !== null} onclick={updates.dismiss}>{t("later")}</button>
    </p>
  {/if}
  <!-- Views stay mounted: a hidden project keeps its terminals. -->
  <main hidden={active !== null}><Home onopen={show} onerror={fail} visible={active === null} /></main>
  <main hidden={active !== COMPUTER}><Computer visible={active === COMPUTER} onerror={fail} /></main>
  {#if active === SETTINGS}<main><Settings projects={tabs} onerror={fail} oninstall={install} /></main>{/if}
  {#each absent as p (p.remote)}
    {#if active === ABSENT + p.remote}
      <main class="elsewhere">
        <Avatar name={p.name} size={64} />
        <h1>{p.name}</h1>
        <p class="muted">{p.remote}</p>
        <p>{t("absentProject")}</p>
        <button class="primary" disabled={cloning} onclick={() => cloneAbsent(p)}>
          <Icon name="pull" />{t(cloning ? "cloning" : "clone")}
        </button>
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
  .app {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  nav {
    display: flex;
    gap: 4px;
    padding: 8px;
    background: var(--rail-bg);
  }
  .tab {
    display: flex;
    align-items: center;
    min-width: 0;
    max-width: 220px;
    height: 34px;
    border-radius: 10px;
    color: var(--muted);
  }
  button.tab {
    flex: none;
    gap: 8px;
    padding: 0 14px 0 12px;
  }
  .end {
    margin-left: auto;
  }
  .tab:hover {
    background: var(--main);
    color: var(--text);
  }
  .tab.on {
    background: var(--line);
    color: var(--strong);
  }
  .name {
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 4px 0 8px;
  }
  .tab .icon {
    width: 22px;
    height: 22px;
    margin-right: 6px;
    border-radius: 6px;
  }
  main {
    background: var(--main-bg);
    flex: 1;
    min-height: 0;
  }
  .absent .name {
    font-style: italic;
  }
  .elsewhere {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 24px;
    text-align: center;
  }
  .elsewhere p {
    margin: 0 0 16px;
  }
  .elsewhere h1 {
    margin: 18px 0 4px;
    font-size: 22px;
    color: var(--strong);
  }
  .error {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin: 0;
    padding: 8px 16px;
    align-items: center;
    background: color-mix(in srgb, var(--danger) 28%, var(--main));
    color: var(--strong);
    user-select: text;
  }
</style>
