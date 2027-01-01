<script lang="ts">
  import Badge from "./Badge.svelte";
  import Icon from "./Icon.svelte";
  import ModelPicker from "./ModelPicker.svelte";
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
      <span class="rank">{i + 1}</span>
      <Badge agent={c.agent} name={nameOf(c.agent)} size={28} />
      <span class="grow cut">{nameOf(c.agent)}</span>
      <div class="model">
        <ModelPicker
          agent={c.agent}
          value={c.model ?? ""}
          label={t("modelOf", { name: nameOf(c.agent) })}
          onchange={(model) => {
            const next = copy();
            next[i].model = model;
            onchange(next);
          }}
        />
      </div>
      <button class="icon" disabled={i === 0} title={t("up")} aria-label={t("up")} onclick={() => move(i, -1)}><Icon name="up" /></button>
      <button
        class="icon"
        disabled={i === list.length - 1}
        title={t("down")}
        aria-label={t("down")}
        onclick={() => move(i, 1)}><Icon name="down" /></button
      >
      <button
        class="icon"
        title={t("removeEntry")}
        aria-label={t("removeEntry")}
        onclick={() => onchange(copy().filter((_, n) => n !== i))}><Icon name="close" /></button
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
    gap: 10px;
    min-height: 44px;
  }
  .icon {
    margin-left: -6px;
  }
  .rank {
    width: 1ch;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .grow {
    flex: 1;
  }
  .model {
    width: 210px;
  }
</style>
