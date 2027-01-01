<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  let { icon, text, children }: { icon?: IconName; text: string; children?: Snippet } = $props();
</script>

<div>
  {#if icon}
    <span><Icon name={icon} size={26} /></span>
  {:else}
    <svg width="220" height="96" viewBox="0 0 220 96" aria-hidden="true">
      <path d="M10 72h200" stroke="#7c87ff" />
      <path d="M44 72c26 0 20-26 46-26h34c26 0 20 26 46 26" stroke="#3cc47c" />
      <path d="M72 50c18-6 14-28 34-28h54" stroke="#ee6fb5" />
      <circle cx="44" cy="72" r="8" fill="#7c87ff" />
      <circle cx="107" cy="46" r="8" fill="#3cc47c" />
      <circle cx="160" cy="22" r="8" fill="#ee6fb5" />
      <circle cx="170" cy="72" r="8" fill="#ffc53d" />
    </svg>
  {/if}
  <p>{text}</p>
  {@render children?.()}
</div>

<style>
  div {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    min-height: min(100%, 260px);
    height: 100%;
    padding: 24px;
    text-align: center;
  }
  span {
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 18px;
    background: var(--hover);
    color: #a9b1ff;
  }
  svg {
    max-width: 100%;
    fill: none;
    stroke-width: 5;
    stroke-linecap: round;
  }
  p {
    max-width: 44ch;
    margin: 0;
    color: var(--muted);
    text-wrap: balance;
  }
</style>
