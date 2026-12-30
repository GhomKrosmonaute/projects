<script lang="ts">
  import type { Removal, Worktree } from "./lib/api";
  import { t } from "./lib/i18n.svelte";

  let { worktree, risk, onconfirm, onclose }: {
    worktree: Worktree;
    risk: Removal;
    onconfirm: () => void;
    onclose: () => void;
  } = $props();

  const show = (node: HTMLDialogElement) => node.showModal();
</script>

<dialog {@attach show} {onclose} aria-label={t("remove")}>
  <h2>{t("remove")} {worktree.branch ?? worktree.head.slice(0, 7)} ?</h2>
  <p class="muted path">{worktree.path}</p>
  <p>{t("removeSafe")}</p>
  {#if risk.changes}<p class="danger">{t("loseChanges")} {risk.changes}</p>{/if}
  {#if risk.ignored.length}
    <p>
      {t("loseIgnored")}
      {risk.ignored.slice(0, 8).join(", ")}{risk.ignored.length > 8 ? `, +${risk.ignored.length - 8}` : ""}
    </p>
  {/if}
  {#if risk.unpushed}
    <p class={{ danger: !worktree.branch }}>{t("unpushed")} {risk.unpushed}. {worktree.branch ? "" : t("loseDetached")}</p>
  {/if}
  <footer>
    <button class="quiet" onclick={onclose}>{t("cancel")}</button>
    <button class="danger-button" onclick={onconfirm}>{t("remove")}</button>
  </footer>
</dialog>

<style>
  p {
    margin: 0 0 10px;
    overflow-wrap: anywhere;
  }
  .danger {
    color: var(--danger);
  }
</style>
