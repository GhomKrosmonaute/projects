<script lang="ts">
  import { t } from "./lib/i18n.svelte";

  let { patch }: { patch: string } = $props();

  const LIMIT = 3000;
  let all = $state(false);

  // Between "diff" and the first "@@", git describes the file: only its name is worth showing.
  const lines = $derived.by(() => {
    const out: { kind: string; text: string }[] = [];
    let header = false;
    for (const text of patch.replace(/\n$/, "").split("\n")) {
      if (text.startsWith("diff --git ")) {
        header = true;
        out.push({ kind: "file", text: text.slice(text.lastIndexOf(" b/") + 3) });
      } else if (text.startsWith("@@")) {
        header = false;
        out.push({ kind: "hunk", text });
      } else if (header) {
        if (/^(Binary|rename from|new file|deleted file)/.test(text)) out.push({ kind: "hunk", text });
      } else if (text) {
        out.push({ kind: text[0] === "+" ? "add" : text[0] === "-" ? "del" : "", text });
      }
    }
    return out;
  });
  const shown = $derived(all ? lines : lines.slice(0, LIMIT));
</script>

{#if lines.length}
  <div class="diff">
    <!-- One block, no spaces between lines: the text can be selected and copied. -->
    <pre>{#each shown as l}<span class={l.kind}>{l.text}{"\n"}</span>{/each}</pre>
    {#if shown.length < lines.length}<button class="quiet" onclick={() => (all = true)}>{t("showAll")}</button>{/if}
  </div>
{:else}
  <p class="muted empty">{t("noDiff")}</p>
{/if}

<style>
  .diff {
    overflow-x: auto;
  }
  pre {
    width: max-content;
    min-width: 100%;
    margin: 0;
    font: var(--code)/1.5 var(--mono);
    tab-size: 4;
    user-select: text;
  }
  span {
    display: block;
    padding: 0 16px;
  }
  .file {
    margin-top: 12px;
    padding-block: 7px;
    background: var(--side);
    color: var(--strong);
    font-weight: 600;
  }
  .file:first-child {
    margin-top: 0;
  }
  .hunk {
    color: var(--muted);
  }
  .add {
    background: #23a55a26;
    color: color-mix(in srgb, var(--good) 75%, var(--strong));
  }
  .del {
    background: #f23f4326;
    color: color-mix(in srgb, var(--danger) 75%, var(--strong));
  }
  .empty {
    padding: 0 16px;
  }
</style>
