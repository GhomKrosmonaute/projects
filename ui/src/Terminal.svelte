<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import ModelPicker from "./ModelPicker.svelte";
  import { api, type AgentEvent, type Message } from "./lib/api";
  import { type Chat, isLive, notify } from "./lib/chats.svelte";
  import { t, time } from "./lib/i18n.svelte";
  import { theme } from "./lib/theme.svelte";

  let { chat, shown, onerror }: { chat: Chat; shown: boolean; onerror: (e: unknown) => void } = $props();

  // svelte-ignore state_referenced_locally
  const id = chat.entry.id;
  const term = new Terminal({
    scrollback: 10000,
    allowTransparency: true,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  $effect(() => {
    const { css, colors, light } = theme;
    // Transparent over the same color: the wallpaper shows, and the contrast stays right.
    term.options.theme = {
      background: `${colors.rail}00`,
      foreground: colors.text,
      cursor: colors.text,
      cursorAccent: colors.rail,
      selectionBackground: `${colors.accent}80`,
      scrollbarSliderBackground: css["--line"],
      scrollbarSliderHoverBackground: colors.muted,
      scrollbarSliderActiveBackground: colors.muted,
    };
    // Agents choose their colors for a dark terminal.
    term.options.minimumContrastRatio = light ? 4.5 : 1;
  });
  $effect(() => {
    term.options.fontFamily = theme.css["--mono"];
    term.options.fontSize = parseFloat(theme.css["--code"]);
    if (term.element?.clientWidth) fit.fit();
  });
  const project = $derived(chat.entry.project.split(/[\\/]/).at(-1) ?? "");

  const send = (data: string) => void api.writeAgent(id, data).catch(onerror);

  /** The modes left by an agent must not reach the next one, and its last screen stays in the history. */
  function handOver(marker: string) {
    term.write("\x1b[?1049l\x1b[!p\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1004l\x1b[?1006l\x1b[?2004l\x1b[?25h\x1b[0m");
    term.write(`\x1b[999;1H\r\n\x1b[1;34m── ${marker} ──\x1b[0m${"\r\n".repeat(term.rows)}\x1b[H`);
  }

  function receive(m: ArrayBuffer | AgentEvent) {
    if (m instanceof ArrayBuffer) return term.write(new Uint8Array(m));
    if (m.type === "title") chat.title = m.title;
    else if (m.type === "model") [chat.model, chat.modelNext] = [m.model ?? "", false];
    else if (m.type === "error") onerror(m.message);
    else if (m.type === "skipped") chat.notice = t("skippedAgent", { name: m.agent, why: m.why });
    else if (m.type === "moved") {
      away(m.machine);
      chat.notice = t("movedTo", { name: m.machine });
    } else if (m.type === "switch") {
      [chat.agent, chat.name] = [m.agent, m.name];
      if (m.reason === "first") return;
      chat.notice = t(m.reason === "relay" ? "relayed" : "returned", { name: m.name });
      handOver(chat.notice);
      notify(project, chat.notice).catch(onerror);
    } else {
      if (m.state === "waiting") {
        chat.notice = t("allExhausted", { time: time(m.until) });
        notify(project, chat.notice).catch(onerror);
      }
      chat.now = m;
    }
  }

  function run() {
    chat.now = { state: "starting" };
    chat.notice = "";
    api.runConversation(id, term.rows, term.cols, receive).then(
      (other) => {
        chat.takingOver = false;
        if (other) away(other);
        else chat.remote = null;
      },
      (e) => {
        chat.now = { state: "exited" };
        onerror(e);
      },
    );
  }

  /** Another computer runs it: what it says is shown here until it hands over. */
  let messages = $state.raw<Message[]>([]);
  function away(machine: string) {
    chat.remote = machine;
    chat.now = { state: "exited" };
  }
  function takeOver() {
    chat.takingOver = true;
    api.takeOver(id).catch(onerror);
  }
  $effect(() => {
    if (!chat.remote) return;
    const check = () =>
      api.sharedConversation(id).then((r) => {
        if (!r) return;
        messages = r.messages;
        if (r.running_on) {
          chat.remote = r.running_on;
          // Asked again: two computers writing at once may have lost the request.
          if (chat.takingOver) api.takeOver(id).catch(onerror);
        } else if (chat.takingOver) run();
        else chat.remote = null;
      }, onerror);
    check();
    const timer = setInterval(check, 5000);
    return () => clearInterval(timer);
  });
  // svelte-ignore state_referenced_locally
  if (chat.entry.elsewhere) chat.notice = t("lastUsedOn", { name: chat.entry.elsewhere });

  // An agent that handles the mouse copies what is selected through the terminal (OSC 52).
  term.parser.registerOscHandler(52, (data) => {
    const text = data.slice(data.indexOf(";") + 1);
    if (text === "?") return true;
    try {
      const bytes = Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
      navigator.clipboard.writeText(new TextDecoder().decode(bytes)).catch(onerror);
    } catch (e) {
      onerror(e);
    }
    return true;
  });
  term.onData(send);
  term.onResize(({ rows, cols }) => void api.resizeAgent(id, rows, cols).catch(onerror));
  term.attachCustomKeyEventHandler((e) => {
    const key = e.key.toLowerCase();
    if (e.key === "Enter" && e.shiftKey) {
      // Terminals have no code for Shift+Enter; agents read this one as a new line.
      if (e.type === "keydown") send("\x1b\r");
      e.preventDefault();
      return false;
    }
    if (e.ctrlKey && e.shiftKey && key === "c") {
      if (e.type === "keydown" && term.hasSelection()) navigator.clipboard.writeText(term.getSelection()).catch(onerror);
      e.preventDefault();
      return false;
    }
    // Left to the browser, which fires `paste`.
    return !(e.ctrlKey && !e.altKey && key === "v");
  });

  function mount(node: HTMLElement) {
    term.open(node);
    // Agents read a pasted image by themselves when they receive Ctrl+V.
    const paste = (e: ClipboardEvent) => {
      if (!e.clipboardData?.getData("text/plain")) send("\x16");
    };
    node.addEventListener("paste", paste, true);
    let started = false;
    const observer = new ResizeObserver(() => {
      if (!node.clientWidth || !node.clientHeight) return;
      fit.fit();
      // Started at its real size, once its project is on screen.
      if (!started && !chat.entry.ended && !chat.entry.elsewhere) run();
      started = true;
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
      term.dispose();
    };
  }

  function setModel(model: string | null) {
    [chat.model, chat.modelNext] = [model ?? "", chat.now.state === "working"];
    api.setModel(id, model).catch(onerror);
    term.focus();
  }

  $effect(() => {
    if (shown) term.focus();
  });
</script>

<div class={["agent", shown && "shown"]} inert={!shown}>
  {#if chat.notice}
    <p role="status">
      <span>{chat.notice}</span>
      <button class="quiet" onclick={() => (chat.notice = "")}>{t("dismiss")}</button>
    </p>
  {/if}
  {#if chat.remote}
    <p role="status">
      <span>{t(chat.takingOver ? "takingOver" : "runningOn", { name: chat.remote })}</span>
      {#if !chat.takingOver}<button class="primary" onclick={takeOver}>{t("takeOver")}</button>{/if}
    </p>
    <ol class="remote">
      {#each messages as m, i (i)}
        <li class={m.role}>{#if m.role === "assistant"}<small>{m.agent}</small>{/if}{m.text}</li>
      {/each}
    </ol>
  {:else if chat.now.state === "exited"}
    <p>
      <span>{t("agentEnded")}</span>
      <button class="primary" onclick={run}>{t("resume")}</button>
    </p>
  {/if}
  <div class={["term", chat.remote && "away"]} {@attach mount}></div>
  {#if isLive(chat)}
    <footer>
      {#if chat.modelNext}<small>{t("modelNext")}</small>{/if}
      <div class="model">
        <ModelPicker agent={chat.agent} value={chat.model} label={t("modelOf", { name: chat.name })} onchange={setModel} />
      </div>
    </footer>
  {/if}
</div>

<style>
  /* Hidden without losing its size: agents draw for the size they were given. */
  .agent {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    visibility: hidden;
    background: var(--rail-bg);
  }
  .shown {
    visibility: visible;
  }
  .term {
    flex: 1;
    min-height: 0;
    margin: 8px 0 8px 10px;
    overflow: hidden;
  }
  footer {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 12px;
    padding: 0 10px 8px;
  }
  footer small {
    color: var(--muted);
  }
  .model {
    width: 230px;
    --rail: var(--side);
  }
  .away {
    display: none;
  }
  .remote {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    margin: 0;
    padding: 16px;
    list-style: none;
    user-select: text;
  }
  .remote li {
    margin-bottom: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .remote .user {
    color: var(--strong);
  }
  .remote small {
    display: block;
    color: var(--muted);
  }
  p {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin: 0;
    padding: 8px 10px 8px 16px;
    background: var(--line);
  }
  /* xterm paints it black, under the color of the theme. */
  .agent :global(.xterm .xterm-viewport) {
    background: none;
  }
</style>
