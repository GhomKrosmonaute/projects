<script lang="ts">
  import { t } from "./lib/i18n.svelte";
  import type { Question } from "./lib/actions";

  let { question, onclose }: { question: Question; onclose: () => void } = $props();

  const show = (node: HTMLDialogElement) => node.showModal();
</script>

<dialog {@attach show} {onclose} aria-label={question.title}>
  <h2>{question.title}</h2>
  <p>{question.text}</p>
  <footer>
    <button class="quiet" onclick={onclose}>{t("cancel")}</button>
    {#each question.answers as a}
      <button
        class={a.kind ?? "quiet"}
        onclick={() => {
          onclose();
          a.run();
        }}>{a.label}</button
      >
    {/each}
  </footer>
</dialog>

<style>
  dialog {
    width: min(580px, 90vw);
  }
  p {
    margin: 0;
  }
  footer {
    flex-wrap: wrap;
  }
</style>
