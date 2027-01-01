<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import { updates } from "./lib/updates.svelte";

  let { oninstall }: { oninstall: () => void } = $props();
  const p = $derived(updates.progress);
</script>

<button class="primary" disabled={p !== null} onclick={oninstall}>
  {p === null ? t("updateNow") : p < 100 ? t("updateLoading", { percent: String(p) }) : t("updateInstalling")}
</button>
