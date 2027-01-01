<script lang="ts">
  import { untrack } from "svelte";
  import { t } from "./lib/i18n.svelte";
  import { LEVELS, modelName, models } from "./lib/models.svelte";

  let { agent, value, label, onchange }: {
    agent: string;
    /** A level or an exact name; empty for the agent's own default. */
    value: string;
    label: string;
    onchange: (model: string | null) => void;
  } = $props();

  const OTHER = "\0other";
  let typing = $state(false);
  const info = $derived(models.info(agent));
  const list = $derived(models.of(agent));
  const levels = $derived(LEVELS.filter((l) => info?.[l]));
  const known = $derived(!value || levels.some((l) => l === value) || list.some((m) => m.id === value));

  $effect(() => {
    void info;
    const id = agent;
    untrack(() => models.load(id));
  });

  function pick(e: Event & { currentTarget: HTMLSelectElement }) {
    const picked = e.currentTarget.value;
    if (picked !== OTHER) return onchange(picked || null);
    e.currentTarget.value = value;
    typing = true;
  }
  function typed(text: string) {
    typing = false;
    if (text.trim() && text.trim() !== value) onchange(text.trim());
  }
</script>

{#if typing}
  <!-- svelte-ignore a11y_autofocus -->
  <input
    autofocus
    {value}
    placeholder={t("modelExact")}
    aria-label={label}
    spellcheck="false"
    onblur={(e) => typing && typed(e.currentTarget.value)}
    onkeydown={(e) => {
      if (e.key === "Enter") typed(e.currentTarget.value);
      else if (e.key === "Escape") typing = false;
    }}
  />
{:else}
  <select {value} aria-label={label} title={label} onchange={pick}>
    <option value="">{t("defaultModel")}</option>
    {#each levels as l}<option value={l}>{modelName(l)} ({info?.[l]})</option>{/each}
    {#if !known}<option {value}>{modelName(value)}</option>{/if}
    {#if list.length}
      <optgroup label={t("allModels")}>
        {#each list as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
      </optgroup>
    {/if}
    <option value={OTHER}>{t("otherModel")}</option>
  </select>
{/if}

<style>
  select,
  input {
    width: 100%;
    min-width: 0;
    text-overflow: ellipsis;
  }
</style>
