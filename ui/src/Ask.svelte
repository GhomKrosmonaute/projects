<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import type { Prompt } from "./lib/actions";

  let { prompt, onclose }: { prompt: Prompt; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let value = $state(prompt.value ?? "");
  let extra = $state("");
  let busy = $state(false);

  const show = (node: HTMLDialogElement) => node.showModal();

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    if (await prompt.run(value, extra)) onclose();
    busy = false;
  }
</script>

<dialog {@attach show} {onclose} aria-label={prompt.title}>
  <form onsubmit={submit}>
    <h2>{prompt.title}</h2>
    {#if prompt.text}<p>{prompt.text}</p>{/if}
    <label>
      {prompt.label}
      {#if prompt.long}
        <textarea bind:value rows="9" required></textarea>
      {:else}
        <input bind:value required={!prompt.optional} spellcheck="false" />
      {/if}
    </label>
    {#if prompt.extra}<label>{prompt.extra}<input bind:value={extra} /></label>{/if}
    <footer>
      <button type="button" class="quiet" onclick={onclose}>{t("cancel")}</button>
      <button class="primary" disabled={busy || (!prompt.optional && !value.trim())}>{prompt.ok}</button>
    </footer>
  </form>
</dialog>

<style>
  label {
    display: grid;
    gap: 6px;
    margin-top: 12px;
  }
  textarea {
    resize: vertical;
  }
  p {
    margin: 0;
  }
</style>
