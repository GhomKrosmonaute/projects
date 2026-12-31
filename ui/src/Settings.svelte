<script lang="ts">
  import AgentEditor from "./AgentEditor.svelte";
  import OrderEditor from "./OrderEditor.svelte";
  import { api, type AgentList, type Choice, type Orders, type Project, type Settings } from "./lib/api";
  import { setLanguage, t } from "./lib/i18n.svelte";

  let { projects, onerror }: { projects: Project[]; onerror: (e: unknown) => void } = $props();

  let settings = $state<Settings | null>(null);
  let known = $state.raw<AgentList>({ agents: [], errors: [] });
  let scope = $state("");
  /** Agent being edited; an empty string for a new one. */
  let editing = $state<string | null>(null);

  const load = () => api.agents().then((l) => (known = l), (e) => onerror(e));
  load();
  api.settings().then((s) => (settings = s), (e) => onerror(e));

  let drives = $state<string[]>([]);
  api.driveFolders().then((d) => (drives = d), (e) => onerror(e));
  async function share(dir: string | null) {
    try {
      settings = await api.setShared(dir);
      setLanguage(settings.language);
      load();
    } catch (e) {
      onerror(e);
    }
  }
  async function pickShared() {
    const dir = await api.pickDirectory();
    if (dir) share(dir);
  }

  /** By remote, so that every computer finds the order of a project. */
  const keyOf = (p: Project) => p.remote ?? p.path;
  const scopes = $derived([...new Set([...projects.map(keyOf), ...Object.keys(settings?.projects ?? {})])]);
  const scopeName = (key: string) => projects.find((p) => keyOf(p) === key)?.name ?? key.split(/[\\/]/).at(-1);
  const kinds = [
    ["conversation", "forConversations"],
    ["completion", "forCompletion"],
  ] as const;

  const orders = (): Orders => {
    if (!scope) return settings!.agents;
    return settings!.projects?.[scope] ?? { conversation: [], completion: [] };
  };
  const usable = (kind: keyof Orders) => known.agents.filter((a) => a.installed && (kind === "conversation" || a.completes));
  const fallback = (kind: keyof Orders): Choice[] =>
    scope && settings!.agents[kind].length ? settings!.agents[kind] : usable(kind).map((a) => ({ agent: a.id }));

  function save(change: (s: Settings) => void) {
    change(settings!);
    api.saveSettings($state.snapshot(settings!)).catch(onerror);
  }
  const setOrder = (kind: keyof Orders, list: Choice[]) =>
    save((s) => {
      const next = { ...orders(), [kind]: list };
      if (!scope) s.agents = next;
      else {
        s.projects = { ...s.projects, [scope]: next };
        if (!next.conversation.length && !next.completion.length) delete s.projects[scope];
      }
    });
</script>

<div class="page">
  <div class="body">
    {#if editing !== null}
      <AgentEditor
        id={editing}
        info={known.agents.find((a) => a.id === editing)}
        onclose={() => {
          editing = null;
          load();
        }}
      />
    {:else if settings}
      <h1>{t("settings")}</h1>
      <label class="line">
        {t("language")}
        <select
          value={settings.language ?? ""}
          onchange={(e) => {
            const language = e.currentTarget.value || null;
            save((s) => (s.language = language));
            setLanguage(language);
          }}
        >
          <option value="">{t("systemLanguage")}</option>
          <option value="fr">Français</option>
          <option value="en">English</option>
        </select>
      </label>

      <h2>{t("sharing")}</h2>
      <p class="muted">{t("sharingHelp")}</p>
      {#if settings.shared}
        <p class="line">
          <span class="cut" title={settings.shared}>{t("sharingIn", { path: settings.shared })}</span>
          <button class="quiet" onclick={() => share(null)}>{t("sharingStop")}</button>
        </p>
      {:else}
        <div class="choices">
          {#each drives as d (d)}
            <button class="primary" onclick={() => share(d)}>{t("sharingUse", { path: d })}</button>
          {/each}
          <button class="quiet" onclick={pickShared}>{t("sharingPick")}</button>
        </div>
        {#if !drives.length}<p class="muted">{t("sharingNoDrive")}</p>{/if}
      {/if}

      <h2>{t("order")}</h2>
      <p class="muted">{t("orderHelp")}</p>
      <label class="line">
        {t("scope")}
        <select bind:value={scope}>
          <option value="">{t("everyProject")}</option>
          {#each scopes as s}<option value={s}>{scopeName(s)}</option>{/each}
        </select>
      </label>
      {#each kinds as [kind, label]}
        <h3>{t(label)}</h3>
        <OrderEditor
          list={orders()[kind]}
          fallback={fallback(kind)}
          fallbackLabel={scope ? "globalOrder" : "defaultOrder"}
          agents={known.agents.filter((a) => kind === "conversation" || a.completes)}
          onchange={(l) => setOrder(kind, l)}
        />
      {/each}

      <h2>{t("agents")}</h2>
      {#each known.errors as [file, why]}
        <p class="bad">{t("badFile")} : {file}<br />{why}</p>
      {/each}
      <ul>
        {#each known.agents as a (a.id)}
          <li>
            <span class="who">{a.name}</span>
            {#if !a.installed}<small class="muted">{t("notInstalled")}</small>{/if}
            {#if a.builtin && a.custom}<small class="muted">{t("customized")}</small>{/if}
            <button class="quiet" aria-label={`${t("editAgent")} ${a.name}`} onclick={() => (editing = a.id)}
              >{t("editAgent")}</button
            >
          </li>
        {/each}
      </ul>
      <button class="quiet" onclick={() => (editing = "")}>+ {t("addAgent")}</button>
    {/if}
  </div>
</div>

<style>
  .page {
    height: 100%;
    overflow-y: auto;
  }
  .body {
    max-width: 720px;
    margin: 0 auto;
    padding: 24px;
  }
  h1 {
    margin: 0 0 20px;
    font-size: 20px;
    color: var(--strong);
  }
  h2 {
    margin: 32px 0 4px;
    font-size: 16px;
    color: var(--strong);
  }
  h3 {
    margin: 20px 0 6px;
    font-size: 14px;
    font-weight: 600;
  }
  p {
    margin: 0 0 12px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 12px;
  }
  .line select {
    width: 240px;
  }
  ul {
    list-style: none;
    margin: 12px 0 8px;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 0 6px 12px;
    border-radius: 6px;
  }
  li:hover {
    background: var(--side);
  }
  .who {
    flex: 1;
  }
  .bad {
    color: var(--danger);
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
