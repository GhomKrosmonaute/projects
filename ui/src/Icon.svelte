<script lang="ts" module>
  const PATHS = {
    home: "M2.5 7.2 8 2.7l5.5 4.5v5.3a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1zM6.3 13.5V9.7h3.4v3.8",
    settings: "M2 4.5h6.5M12.5 4.5H14M2 11.5h1.5M7.5 11.5H14M8.5 4.5a2 2 0 1 0 4 0 2 2 0 1 0-4 0M3.5 11.5a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
    close: "m4.2 4.2 7.6 7.6M11.8 4.2l-7.6 7.6",
    plus: "M8 3v10M3 8h10",
    chevron: "m4 6 4 4 4-4",
    branch: "M4.5 5.5v5M4.5 10.2c0-3.2 7-1.4 7-4.7M2.8 3.8a1.7 1.7 0 1 0 3.4 0 1.7 1.7 0 1 0-3.4 0M2.8 12.2a1.7 1.7 0 1 0 3.4 0 1.7 1.7 0 1 0-3.4 0M9.8 3.8a1.7 1.7 0 1 0 3.4 0 1.7 1.7 0 1 0-3.4 0",
    commit: "M1.5 8h3.7M10.8 8h3.7M5.2 8a2.8 2.8 0 1 0 5.6 0 2.8 2.8 0 1 0-5.6 0",
    changes: "M8 2.5v6M5 5.5h6M5 12.5h6",
    folder: "M2 4.5a1 1 0 0 1 1-1h3.2l1.5 1.8H13a1 1 0 0 1 1 1v5.2a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z",
    file: "M4 2.5h5L12.5 6v7a.5.5 0 0 1-.5.5H4a.5.5 0 0 1-.5-.5V3a.5.5 0 0 1 .5-.5M9 2.5V6h3.5",
    fetch: "M13 8a5 5 0 1 1-1.6-3.7M13 2.3v2.9h-2.9",
    pull: "M8 2.5v8M4.7 7.5 8 10.8l3.3-3.3M3 13.5h10",
    push: "M8 11V3M4.7 6 8 2.7 11.3 6M3 13.5h10",
    up: "M8 13V3.5M4.2 7.3 8 3.5l3.8 3.8",
    down: "M8 3v9.5M4.2 8.7 8 12.5l3.8-3.8",
    play: "M5 3.2v9.6L12.6 8z",
    stop: "M4.2 4.2h7.6v7.6H4.2z",
    spark: "M7 2.5 8.4 6.6 12.5 8 8.4 9.4 7 13.5 5.6 9.4 1.5 8l4.1-1.4zM12.8 2v3M11.3 3.5h3",
    panel: "M2.5 3.5h11v9h-11zM9.8 3.5v9",
    terminal: "M2.5 3h11a.5.5 0 0 1 .5.5v9a.5.5 0 0 1-.5.5h-11a.5.5 0 0 1-.5-.5v-9a.5.5 0 0 1 .5-.5M4.8 6 7 8l-2.2 2M8.5 10.3h2.7",
    lock: "M3.8 7.3h8.4v6H3.8zM5.5 7.3V5a2.5 2.5 0 0 1 5 0v2.3",
    check: "m3 8.5 3.3 3.3L13 4.8",
    edit: "m10.3 3.2 2.5 2.5-7 7-3.1.6.6-3.1z",
  };
  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name, size = 16 }: { name: IconName; size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 16 16" aria-hidden="true"><path d={PATHS[name]} /></svg>

<style>
  svg {
    flex: none;
    display: block;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
