<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { api, type AgentEvent } from "./lib/api";
  import { type Chat, notify } from "./lib/chats.svelte";
  import { t, time } from "./lib/i18n.svelte";

  let { chat, shown, onerror }: { chat: Chat; shown: boolean; onerror: (e: unknown) => void } = $props();

  // svelte-ignore state_referenced_locally
  const id = chat.entry.id;
  const term = new Terminal({
    fontFamily: '"JetBrains Mono", "Cascadia Mono", "DejaVu Sans Mono", Menlo, Consolas, monospace',
    fontSize: 13,
    scrollback: 10000,
    theme: {
      background: "#1e1f22",
      foreground: "#dbdee1",
      cursor: "#dbdee1",
      selectionBackground: "#5865f280",
      scrollbarSliderBackground: "#3f4147",
      scrollbarSliderHoverBackground: "#4e5058",
      scrollbarSliderActiveBackground: "#4e5058",
    },
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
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
    else if (m.type === "error") onerror(m.message);
    else if (m.type === "skipped") chat.notice = t("skippedAgent", { name: m.agent, why: m.why });
    else if (m.type === "switch") {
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
    api.runConversation(id, term.rows, term.cols, receive).catch((e) => {
      chat.now = { state: "exited" };
      onerror(e);
    });
  }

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
      if (!started && !chat.entry.ended) run();
      started = true;
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
      term.dispose();
    };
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
  {#if chat.now.state === "exited"}
    <p>
      <span>{t("agentEnded")}</span>
      <button class="primary" onclick={run}>{t("resume")}</button>
    </p>
  {/if}
  <div class="term" {@attach mount}></div>
</div>

<style>
  /* Hidden without losing its size: agents draw for the size they were given. */
  .agent {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    visibility: hidden;
    background: var(--rail);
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
  p {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin: 0;
    padding: 6px 8px 6px 12px;
    background: var(--side);
  }
</style>
