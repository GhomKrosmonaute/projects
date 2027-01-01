<script lang="ts">
  import { colorOf, initials } from "./lib/looks.svelte";

  let { name, size = 28 }: { name: string; size?: number } = $props();
</script>

<span style:--size={`${size}px`} style:background={colorOf(name)} aria-hidden="true">{initials(name)}</span>

<style>
  span {
    flex: none;
    display: grid;
    place-items: center;
    width: var(--size);
    height: var(--size);
    border-radius: 30%;
    color: var(--ink);
    font-size: calc(var(--size) * 0.42);
    font-style: normal;
    font-weight: 700;
    line-height: 1;
  }
</style>
