<script lang="ts">
  import Badge from "./Badge.svelte";
  import Icon from "./Icon.svelte";
  import type { Choice, LaunchOption } from "./lib/api";
  import type { Chat } from "./lib/chats.svelte";
  import { t } from "./lib/i18n.svelte";
  import { LEVELS, modelName } from "./lib/models.svelte";

  interface Props {
    options: LaunchOption[];
    /** The agent that the button stops. */
    live?: Chat;
    onlaunch: (choice: Choice) => void;
    onstop: (chat: Chat) => void;
  }
  let { options, live, onlaunch, onstop }: Props = $props();

  let menu = $state<HTMLDetailsElement>();
  /** For the agents launched from the menu; empty: as in the settings. */
  let level = $state("");

  function launch(choice: Choice) {
    if (menu) menu.open = false;
    onlaunch(choice);
  }
</script>

{#if options.length}
  <div class="launch">
    {#if live}
      <button class="primary stop" title={`${t("stopAgent")} ${live.name}`} onclick={() => onstop(live)}><Icon name="stop" size={14} /><span>{t("stopAgent")} {live.name}</span></button>
    {:else}
      <button class="primary" title={`${t("launch")} ${options[0].name}`} onclick={() => launch(options[0])}><Icon name="play" size={14} /><span>{t("launch")} {options[0].name}</span></button>
    {/if}
    <details
      bind:this={menu}
      onfocusout={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node)) e.currentTarget.open = false;
      }}
    >
      <summary class={["primary", live && "stop"]} title={t("launchOther")} aria-label={t("launchOther")}><Icon name="chevron" /></summary>
      <div class="menu">
        <div class="levels" role="group" aria-label={t("level")}>
          {#each ["", ...LEVELS] as l}
            <button aria-pressed={level === l} onclick={() => (level = l)}>{l ? modelName(l) : t("levelDefault")}</button>
          {/each}
        </div>
        {#each options as o}
          <button onclick={() => launch(level ? { agent: o.agent, model: level } : o)}><Badge agent={o.agent} name={o.name} />{o.name} {#if level || o.model}<small class="muted">{modelName(level || o.model!)}</small>{/if}</button>
        {/each}
      </div>
    </details>
  </div>
{:else}
  <small class="muted">{t("noAgent")}</small>
{/if}

<style>
  /* The tabs need the room more than the agent's name. */
  @container (width < 460px) {
    .launch > .primary span {
      display: none;
    }
  }
  .launch {
    display: flex;
    position: relative;
  }
  .launch > .primary {
    border-radius: 8px 0 0 8px;
  }
  summary.primary {
    list-style: none;
    width: 30px;
    margin-left: 1px;
    padding: 0;
    border-radius: 0 8px 8px 0;
    cursor: pointer;
  }
  .menu {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 5;
    min-width: 220px;
    margin-top: 6px;
    padding: 6px;
    border-radius: 12px;
    background: var(--rail);
    box-shadow: var(--shade);
    --behind: var(--rail);
  }
  .stop {
    background: var(--line);
    color: var(--strong);
  }
  .stop:hover {
    background: var(--hover);
  }
  .menu .levels {
    display: flex;
    gap: 2px;
    margin-bottom: 6px;
    padding: 3px;
    border-radius: 9px;
    background: var(--side);
  }
  .menu .levels button {
    flex: 1;
    justify-content: center;
    padding: 4px 8px;
    border-radius: 7px;
    color: var(--muted);
  }
  .menu .levels button[aria-pressed="true"] {
    background: var(--line);
    color: var(--strong);
  }
  .menu button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    text-align: left;
    white-space: nowrap;
  }
  .menu button:hover {
    background: var(--hover);
  }
  .menu small {
    margin-left: auto;
  }
  .primary {
    height: 30px;
    padding: 0 10px;
  }
  small {
    flex: none;
    font-size: 12px;
  }
</style>
