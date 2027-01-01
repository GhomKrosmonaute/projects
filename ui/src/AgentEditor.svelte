<script lang="ts">
  import Badge from "./Badge.svelte";
  import { api, type AgentDef, type AgentInfo, type Check } from "./lib/api";
  import { t, type Key } from "./lib/i18n.svelte";

  let { id, info, onclose }: { id: string; info?: AgentInfo; onclose: () => void } = $props();

  const EMPTY = `schema = 1
id = "my-agent"
name = "My agent"

[launch]
command = ["my-agent"]
skip_permissions_args = ["--yolo"]
`;
  /** The text is what is saved; the form writes into it. */
  let source = $state("");
  let def = $state<AgentDef | null>(null);
  let raw = $state(false);
  let error = $state("");
  let busy = $state(false);
  let checks = $state.raw<Check[]>([]);

  const LISTS = [
    ["launchCommand", (d: AgentDef) => d.launch, "command"],
    ["skipArgs", (d: AgentDef) => d.launch, "skip_permissions_args"],
    ["modelArgs", (d: AgentDef) => d.launch, "model_args"],
    ["promptArgs", (d: AgentDef) => d.launch, "prompt_args"],
    ["sessionArgs", (d: AgentDef) => d.launch, "session_args"],
    ["resumeArgs", (d: AgentDef) => d.resume, "args"],
    ["quotaCommand", (d: AgentDef) => d.quota, "command"],
    ["headlessCommand", (d: AgentDef) => d.headless, "command"],
    ["modelOthers", (d: AgentDef) => d.models, "others"],
    ["modelList", (d: AgentDef) => d.models, "list_command"],
    ["modelSwitch", (d: AgentDef) => d.models, "switch"],
  ] as [Key, (d: AgentDef) => Record<string, string[]> | null, string][];

  const linesOf = (d: AgentDef, get: (d: AgentDef) => Record<string, string[]> | null, field: string) =>
    (get(d)?.[field] ?? []).map((a) => (field === "switch" ? a.replaceAll("\r", "\\r").replaceAll("\x1b", "\\e") : a || '""'));
  const NAMES = [
    ["modelLow", "low"],
    ["modelMedium", "medium"],
    ["modelHigh", "high"],
    ["modelPattern", "list_pattern"],
  ] as const;

  async function guard(f: () => Promise<void>) {
    error = "";
    busy = true;
    try {
      await f();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
  async function read(text: string) {
    source = text;
    def = await api.parseAgent(text);
  }
  // svelte-ignore state_referenced_locally
  guard(async () => read(id ? await api.agentSource(id) : EMPTY));

  /** An untouched form keeps the text as it was, comments included. */
  let touched = false;
  async function sync() {
    if (raw) await read(source);
    else if (touched && def) source = await api.renderAgent($state.snapshot(def) as AgentDef);
    touched = false;
  }

  function setList(label: Key, get: (d: AgentDef) => Record<string, string[]> | null, field: string, text: string) {
    const d = def!;
    const list = text.split("\n").filter((l) => l.trim());
    // An empty argument is written as in a shell, and control keys by their usual names.
    for (const [i, l] of list.entries())
      list[i] = field === "switch" ? l.replaceAll("\\r", "\r").replaceAll("\\e", "\x1b") : l.trim() === '""' ? "" : l;
    touched = true;
    const part = get(d);
    // An empty command turns the function off.
    if (label === "resumeArgs") d.resume = list.length ? { args: list } : null;
    else if (label === "headlessCommand" && !part) d.headless = { command: list, timeout_secs: 12 };
    else if (label === "headlessCommand" && !list.length) d.headless = null;
    else if (label === "quotaCommand" && !part)
      d.quota = { command: list, retry_after_secs: 1800 } as AgentDef["quota"];
    else part![field] = list;
  }
</script>

<header>
  {#if id}<Badge agent={id} name={def?.name ?? id} size={36} />{/if}
  <h1>{def?.name ?? id}</h1>
  <button
    class="quiet"
    disabled={busy}
    onclick={() =>
      guard(async () => {
        await sync();
        raw = !raw;
      })}>{raw ? t("form") : "TOML"}</button
  >
</header>

{#if raw || !def}
  <textarea class="source" bind:value={source} spellcheck="false" aria-label="TOML"></textarea>
{:else}
  <p class="muted">{t("argHelp")}</p>
  <div class="form">
    <label>
      {t("agentId")}
      <input bind:value={def.id} disabled={!!id} oninput={() => (touched = true)} spellcheck="false" />
    </label>
    <label>{t("agentName")}<input bind:value={def.name} oninput={() => (touched = true)} /></label>
    {#each LISTS as [label, get, field]}
      <label>
        {t(label)}
        <textarea
          rows={Math.min(Math.max(linesOf(def, get, field).length, 1), 6)}
          value={linesOf(def, get, field).join("\n")}
          onchange={(e) => setList(label, get, field, e.currentTarget.value)}
          spellcheck="false"
        ></textarea>
      </label>
    {/each}
    {#each NAMES as [label, field]}
      <label>
        {t(label)}
        <input
          value={def.models[field] ?? ""}
          onchange={(e) => {
            def!.models[field] = e.currentTarget.value.trim() || null;
            touched = true;
          }}
          spellcheck="false"
        />
      </label>
    {/each}
  </div>
{/if}

{#if error}<p class="bad" role="alert">{error}</p>{/if}
{#if checks.length}
  <ul>
    {#each checks as c}
      <li>
        <span class={["mark", c.ok === true && "good", c.ok === false && "bad"]}>{c.ok === null ? "–" : c.ok ? "✓" : "✗"}</span>
        <span>{t(`check${c.what[0].toUpperCase()}${c.what.slice(1)}` as Key)}</span>
        <span class="muted detail">{c.ok === null ? t("undeclared") : c.detail}</span>
      </li>
    {/each}
  </ul>
{/if}

<footer>
  {#if info?.custom}
    <button class="quiet" disabled={busy} onclick={() => guard(() => api.deleteAgent(id).then(onclose))}
      >{t(info.builtin ? "reset" : "deleteAgent")}</button
    >
  {/if}
  <span class="grow"></span>
  <button class="quiet" onclick={onclose}>{t("cancel")}</button>
  <button
    class="quiet"
    disabled={busy}
    onclick={() =>
      guard(async () => {
        checks = [];
        await sync();
        checks = await api.testAgent(source);
      })}>{busy ? t("testing") : t("test")}</button
  >
  <button
    class="primary"
    disabled={busy}
    onclick={() =>
      guard(async () => {
        await sync();
        await api.saveAgent(source);
        onclose();
      })}>{t("save")}</button
  >
</footer>

<style>
  header,
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  header {
    gap: 12px;
    margin: 12px 0 16px;
  }
  footer {
    margin-top: 20px;
  }
  h1 {
    flex: 1;
    margin: 0;
    font-size: 24px;
    color: var(--strong);
  }
  .grow {
    flex: 1;
  }
  .form {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
  label {
    display: grid;
    align-content: start;
    gap: 6px;
  }
  textarea {
    resize: vertical;
    overflow-wrap: anywhere;
    field-sizing: content;
    font: 12.5px/1.5 var(--mono);
  }
  .source {
    width: 100%;
    height: 50vh;
    field-sizing: fixed;
    margin-top: 12px;
  }
  ul {
    list-style: none;
    margin: 16px 0 0;
    padding: 0;
  }
  li {
    display: grid;
    grid-template-columns: 16px 110px 1fr;
    gap: 8px;
    padding: 5px 0;
  }
  .detail {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
  }
  .good {
    color: #6fe0a3;
  }
  .bad {
    color: var(--danger);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
  }
</style>
