<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import { panels } from "./lib/panels.svelte";

  /** Sits on the edge of `panel`, in the same grid. */
  let { side, panel }: { side: "left" | "right"; panel?: HTMLElement } = $props();

  const MIN = 170;
  /** What the work in the middle always keeps. */
  const MIDDLE = 320;
  let held = $state<{ x: number; width: number } | null>(null);
  let now = $state(0);

  $effect(() => {
    if (!panel) return;
    const observer = new ResizeObserver(() => (now = Math.round(panel.offsetWidth)));
    observer.observe(panel);
    return () => observer.disconnect();
  });

  function resize(width: number) {
    const grid = panel!.parentElement!;
    const middle = grid.querySelector(":scope > section") as HTMLElement;
    const max = panel!.offsetWidth + middle.offsetWidth - MIDDLE;
    panels.set(side, Math.max(MIN, Math.min(width, max)));
  }
  function key(e: KeyboardEvent) {
    const by = { ArrowLeft: -16, ArrowRight: 16 }[e.key];
    if (!by) return;
    e.preventDefault();
    resize(panel!.offsetWidth + (side === "left" ? by : -by));
  }
</script>

<!-- A separator that can be moved is a control: the rules below only know the fixed one. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class={[side, held && "held"]}
  role="separator"
  aria-orientation="vertical"
  aria-label={t("resizePanel")}
  aria-valuenow={now}
  aria-valuemin={MIN}
  title={t("resizePanel")}
  tabindex="0"
  onpointerdown={(e) => {
    if (e.button) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    held = { x: e.clientX, width: panel!.offsetWidth };
  }}
  onpointermove={(e) => held && resize(held.width + (side === "left" ? e.clientX - held.x : held.x - e.clientX))}
  onlostpointercapture={() => (held = null)}
  ondblclick={() => panels.set(side)}
  onkeydown={key}
></div>

<style>
  div {
    grid-row: 1;
    z-index: 4;
    width: 7px;
    cursor: col-resize;
    touch-action: none;
  }
  .left {
    grid-column: 1;
    justify-self: end;
    margin-right: -5px;
  }
  .right {
    grid-column: 3;
    justify-self: start;
    margin-left: -2px;
  }
  div::after {
    content: "";
    display: block;
    width: 3px;
    height: 100%;
    margin: auto;
    border-radius: 2px;
  }
  div:hover::after,
  div:focus-visible::after,
  .held::after {
    background: var(--accent);
  }
  div:focus-visible {
    outline: none;
  }
</style>
