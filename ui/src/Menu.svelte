<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Action, MenuAt } from "./lib/actions";
  import { t } from "./lib/i18n.svelte";

  let { at, onclose }: { at: MenuAt; onclose: () => void } = $props();

  let inside = $state.raw<Action | null>(null);
  const items = $derived(inside?.items ?? at.items);
  let width = $state(0);
  let height = $state(0);

  function pick(e: MouseEvent, a: Action) {
    e.stopPropagation();
    if (a.items) return (inside = a);
    onclose();
    a.run?.();
  }
  function onkeydown(e: KeyboardEvent) {
    const menu = e.currentTarget as HTMLElement;
    const buttons = [...menu.querySelectorAll("button")];
    const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown") buttons[(i + 1) % buttons.length].focus();
    else if (e.key === "ArrowUp") buttons.at(i - 1)?.focus();
    else if (e.key === "ArrowLeft" && inside) inside = null;
    else if (e.key === "ArrowRight" && !inside && items[i]?.items) inside = items[i];
    else if (e.key === "Tab") onclose();
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
  // Again each time the list changes; the focus returns where it was once closed.
  const focusFirst = (node: HTMLElement) => {
    void items;
    node.querySelector("button")?.focus();
  };
  const giveBack = () => {
    const before = document.activeElement as HTMLElement | null;
    return () => document.activeElement === document.body && before?.focus();
  };
</script>

<svelte:window onclick={onclose} onblur={onclose} onresize={onclose} onkeydown={(e) => e.key === "Escape" && onclose()} />

<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:left={`${Math.max(8, Math.min(at.x, innerWidth - width - 8))}px`}
  style:top={`${Math.max(8, Math.min(at.above ? at.y - height : at.y, innerHeight - height - 8))}px`}
  {onkeydown}
  oncontextmenu={(e) => e.preventDefault()}
  {@attach giveBack}
  {@attach focusFirst}
>
  {#if inside}
    <button
      class="back"
      role="menuitem"
      aria-label={`${t("back")} (${inside.label})`}
      onclick={(e) => {
        e.stopPropagation();
        inside = null;
      }}><Icon name="chevron" size={14} /><span class="cut">{inside.label}</span></button
    >
  {/if}
  {#each items as a}
    {#if a.apart && a !== items[0]}<hr />{/if}
    <button class={[a.danger && "danger"]} role="menuitem" aria-haspopup={a.items ? "menu" : undefined} title={a.label} onclick={(e) => pick(e, a)}>
      <span class="cut">{a.label}</span>{#if a.items}<span class="into"><Icon name="chevron" size={14} /></span>{/if}
    </button>
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 5;
    width: max-content;
    min-width: 220px;
    max-width: min(360px, 100vw - 16px);
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    padding: 6px;
    border-radius: 12px;
    background: var(--rail);
    box-shadow: var(--shade);
    outline: 0;
  }
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 10px;
    text-align: left;
  }
  button > .cut {
    flex: 1;
  }
  button:hover,
  button:focus {
    background: var(--accent);
    color: var(--on-accent);
  }
  .danger {
    color: var(--danger);
  }
  .danger:hover,
  .danger:focus {
    background: #c9353b;
    color: #fff;
  }
  .into {
    rotate: -90deg;
  }
  .back {
    font-weight: 600;
    color: var(--strong);
  }
  .back :global(svg) {
    rotate: 90deg;
  }
  hr {
    margin: 6px 4px;
    border: 0;
    border-top: 1px solid var(--line);
  }
</style>
