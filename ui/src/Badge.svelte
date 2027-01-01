<script lang="ts">
  import type { AgentState } from "./lib/api";
  import { looks } from "./lib/looks.svelte";

  /** An agent and, like a presence, what it is doing. */
  let { agent, name, state, size = 22 }: { agent: string; name: string; state?: AgentState["state"]; size?: number } = $props();
</script>

<span style:--size={`${size}px`} style:background={looks.agent(agent)} class={{ off: state === "exited" }} aria-hidden="true">
  {name.slice(0, 1).toUpperCase()}
  {#if state}<i class={state}></i>{/if}
</span>

<style>
  span {
    position: relative;
    flex: none;
    display: grid;
    place-items: center;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    color: var(--ink);
    font-size: calc(var(--size) * 0.5);
    font-weight: 700;
    line-height: 1;
  }
  .off {
    filter: saturate(0.35) brightness(0.8);
  }
  i {
    position: absolute;
    right: -4px;
    bottom: -4px;
    width: 9px;
    height: 9px;
    border: 2px solid var(--behind, var(--side));
    border-radius: 50%;
    background: var(--muted);
  }
  .working {
    background: #43d787;
    animation: pulse 1.6s ease-in-out infinite;
  }
  .idle {
    background: #8f99ff;
  }
  .trust,
  .waiting {
    background: var(--sun);
  }
  @keyframes pulse {
    50% {
      box-shadow: 0 0 0 3px #43d78740;
    }
  }
</style>
