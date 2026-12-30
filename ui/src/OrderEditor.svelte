<script lang="ts">
  import type { AgentInfo, Choice } from "./lib/api";
  import { t, type Key } from "./lib/i18n.svelte";

  let { list, fallback, fallbackLabel, agents, onchange }: {
    list: Choice[];
    fallback: Choice[];
    fallbackLabel: Key;
    agents: AgentInfo[];
    onchange: (list: Choice[]) => void;
  } = $props();

  const nameOf = (id: string) => agents.find((a) => a.id === id)?.name ?? id;
  const copy = () => list.map((c) => ({ ...c }));
  function move(i: number, by: number) {
    const next = copy();
    next.splice(i + by, 0, ...next.splice(i, 1));
    onchange(next);
  }
</script>

{#if !list.length}
  <div class="row">
    <span class="muted grow">{t(fallbackLabel, { list: fallback.map((c) => nameOf(c.agent)).join(", ") || "–" })}</span>
    <button class="quiet" disabled={!fallback.length} onclick={() => onchange(fallback.map((c) => ({ ...c })))}
      >{t("customize")}</button
    >
  </div>
{:else}
  {#each list as c, i}
    <div class="row">
      <span class="grow">{i + 1}. {nameOf(c.agent)}</span>
      <input
        value={c.model ?? ""}
        placeholder={t("defaultModel")}
        aria-label={`${t("model")} ${nameOf(c.agent)}`}
        spellcheck="false"
        onchange={(e) => {
          const next = copy();
          next[i].model = e.currentTarget.value.trim() || null;
          onchange(next);
        }}
      />
      <button class="quiet" disabled={i === 0} title={t("up")} aria-label={t("up")} onclick={() => move(i, -1)}>↑</button>
      <button
        class="quiet"
        disabled={i === list.length - 1}
        title={t("down")}
        aria-label={t("down")}
        onclick={() => move(i, 1)}>↓</button
      >
      <button
        class="quiet"
        title={t("removeEntry")}
        aria-label={t("removeEntry")}
        onclick={() => onchange(copy().filter((_, n) => n !== i))}>×</button
      >
    </div>
  {/each}
  <div class="row">
    <!-- The same agent may come back with another model. -->
    <select
      value=""
      aria-label={t("add")}
      onchange={(e) => {
        onchange([...copy(), { agent: e.currentTarget.value }]);
        e.currentTarget.value = "";
      }}
    >
      <option value="" disabled>{t("add")}…</option>
      {#each agents as a}<option value={a.id}>{a.name}</option>{/each}
    </select>
    <span class="grow"></span>
    <button class="quiet" onclick={() => onchange([])}>{t("backToDefault")}</button>
  </div>
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 40px;
    padding-left: 12px;
  }
  .grow {
    flex: 1;
  }
  input {
    width: 190px;
    padding: 5px 10px;
  }
  select {
    padding-block: 5px;
  }
</style>
