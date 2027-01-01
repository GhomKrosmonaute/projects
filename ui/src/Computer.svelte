<script lang="ts">
  import Badge from "./Badge.svelte";
  import Confirm from "./Confirm.svelte";
  import Empty from "./Empty.svelte";
  import Icon from "./Icon.svelte";
  import Launcher from "./Launcher.svelte";
  import Splitter from "./Splitter.svelte";
  import Terminal from "./Terminal.svelte";
  import type { Question } from "./lib/actions";
  import { api, type Choice, type LaunchOption } from "./lib/api";
  import { Chat, chats, isLive, stateKey } from "./lib/chats.svelte";
  import { t } from "./lib/i18n.svelte";
  import { panels } from "./lib/panels.svelte";

  let { visible, onerror }: { visible: boolean; onerror: (e: unknown) => void } = $props();

  let place = $state.raw({ project: "", folder: "" });
  let options = $state.raw<LaunchOption[]>([]);
  let question = $state.raw<Question | null>(null);
  let picked = $state("");
  let left = $state<HTMLElement>();
  let refusedTrust = false;

  const list = $derived(chats.of(place.project));
  const shown = $derived(list.find((c) => c.entry.id === picked) ?? list.at(-1));
  const nameOf = (agent: string) => options.find((o) => o.agent === agent)?.name ?? agent;

  // Agents resume when the tab is first displayed.
  let loaded = false;
  async function load() {
    const first = !loaded;
    loaded = true;
    try {
      if (first) place = await api.computer();
      if (!place.project) return;
      options = await api.launchOptions(place.project);
      if (first) for (const e of await api.conversations(place.project)) chats.add(new Chat(e, nameOf(e.agent)));
    } catch (e) {
      if (first) loaded = false;
      onerror(e);
    }
  }
  $effect(() => {
    if (visible) load();
  });

  async function start(choice: Choice) {
    try {
      const entry = await api.createConversation(place.project, place.folder, { agent: choice.agent, model: choice.model });
      chats.add(new Chat(entry, nameOf(entry.agent)));
      picked = entry.id;
    } catch (e) {
      onerror(e);
    }
  }
  async function launch(choice: Choice) {
    try {
      if (refusedTrust || (await api.trusted(place.project))) return await start(choice);
    } catch (e) {
      return onerror(e);
    }
    question = {
      title: t("computerTrustTitle"),
      text: t("computerTrustText"),
      answers: [
        {
          label: t("trustNo"),
          run: () => {
            refusedTrust = true;
            start(choice);
          },
        },
        { label: t("trustYes"), kind: "primary", run: () => void api.trust(place.project).then(() => start(choice), onerror) },
      ],
    };
  }
  /** The conversation stays, ready to be resumed. */
  const stop = (chat: Chat) =>
    api.stopAgent(chat.entry.id).then(() => {
      chat.entry.ended = true;
      chat.now = { state: "exited" };
    }, onerror);
  function close(chat: Chat) {
    const { id } = chat.entry;
    const run = () => {
      chats.remove((c) => c.entry.id === id);
      api.closeConversation(id).catch(onerror);
    };
    if (chat.now.state !== "working") return run();
    question = {
      title: t("closeAgent"),
      text: t("closeWorking"),
      answers: [{ label: t("stopAndClose"), kind: "danger-button", run }],
    };
  }
</script>

<div class="computer" style:--left={panels.css("left")}>
  <aside bind:this={left}>
    <h2>{t("conversations")}</h2>
    {#each list as c (c.entry.id)}
      <div class={["item", c === shown && "on"]}>
        <button class="name" title={`${c.name}: ${t(stateKey(c.now))}\n${c.title || t("newConversation")}`} onclick={() => (picked = c.entry.id)}>
          <Badge agent={c.agent} name={c.name} state={c.now.state} />
          <span class="what">
            <span class="cut">{c.title || t("newConversation")}</span>
            <small class="cut">{c.name}, {t(stateKey(c.now))}</small>
          </span>
        </button>
        <button class="icon" title={t("closeAgent")} aria-label={`${t("closeAgent")} ${c.title || c.name}`} onclick={() => close(c)}><Icon name="close" size={14} /></button>
      </div>
    {/each}
    {#if options.length}
      <button class="quiet add" onclick={() => launch(options[0])}><Icon name="plus" />{t("newConversation")}</button>
    {/if}
  </aside>
  <Splitter side="left" panel={left} />
  <section>
    <div class="top">
      <span class="where cut" title={place.folder}><Icon name="folder" /><span class="cut">{place.folder}</span></span>
      <Launcher {options} live={shown && isLive(shown) ? shown : undefined} onlaunch={launch} onstop={stop} />
    </div>
    <div class="views">
      {#if !shown}<Empty icon="terminal" text={t("computerHelp")} />{/if}
      {#each list as c (c.entry.id)}
        <Terminal chat={c} shown={visible && c === shown} {onerror} />
      {/each}
    </div>
  </section>
</div>
{#if question}
  <Confirm {question} onclose={() => (question = null)} />
{/if}

<style>
  .computer {
    height: 100%;
    display: grid;
    grid-template-columns: min(var(--left, 240px), 35%) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  aside {
    grid-area: 1 / 1;
    overflow-y: auto;
    padding: 12px 10px;
    background: var(--side-bg);
  }
  section {
    grid-area: 1 / 2;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  h2 {
    margin: 4px 8px 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
  }
  .item {
    position: relative;
    margin-top: 2px;
    border-radius: 10px;
  }
  .item:hover,
  .item.on {
    background: var(--hover);
    --behind: var(--hover);
  }
  .item.on {
    color: var(--strong);
  }
  .name {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 10px;
    text-align: left;
  }
  .item:hover .name {
    padding-right: 34px;
  }
  .item .icon {
    position: absolute;
    top: calc(50% - 11px);
    right: 6px;
    width: 22px;
    height: 22px;
    border-radius: 6px;
    opacity: 0;
  }
  .item:hover .icon,
  .item .icon:focus-visible {
    opacity: 1;
    background: var(--hover);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: grid;
    line-height: 1.3;
  }
  small {
    font-size: 12px;
    color: var(--muted);
  }
  .add {
    width: 100%;
    margin-top: 12px;
  }
  .top {
    position: relative;
    z-index: 5;
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 48px;
    padding: 0 10px 0 16px;
    container-type: inline-size;
  }
  .where {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
  }
  .views {
    flex: 1;
    min-height: 0;
    position: relative;
  }
</style>
