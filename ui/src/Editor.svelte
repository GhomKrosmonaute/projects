<script lang="ts">
  import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
  import { bracketMatching, defaultHighlightStyle, indentOnInput, indentUnit, LanguageDescription, syntaxHighlighting } from "@codemirror/language";
  import { languages } from "@codemirror/language-data";
  import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
  import { Compartment, EditorState, Prec, type Text } from "@codemirror/state";
  import { oneDarkHighlightStyle } from "@codemirror/theme-one-dark";
  import {
    drawSelection,
    EditorView,
    highlightActiveLine,
    highlightActiveLineGutter,
    keymap,
    lineNumbers,
    type ViewUpdate,
  } from "@codemirror/view";
  import { onDestroy, untrack } from "svelte";
  import { api } from "./lib/api";
  import { docs, type Doc } from "./lib/docs.svelte";
  import { ghostKeys, ghostText, suggest } from "./lib/ghost";
  import { t } from "./lib/i18n.svelte";
  import { theme } from "./lib/theme.svelte";

  let { doc, shown, tick, onerror }: { doc: Doc; shown: boolean; tick: number; onerror: (e: unknown) => void } = $props();

  // What the prompt can hold.
  const [BEFORE, AFTER] = [6000, 2000];

  let host: HTMLDivElement;
  let view = $state.raw<EditorView>();
  let failed = $state("");
  let isPrivate = $state(false);
  let saving = $state(false);
  let note = $state("");
  /** The file changed on disk while there are unsaved edits, or disappeared. */
  let disk = $state.raw<{ text: string; version: string } | "missing" | null>(null);

  let known: string | null = null;
  let saved: Text;
  let eol = "\n";
  // Answers to an older question are dropped.
  let reading = 0;
  let asking = 0;
  let waiting = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const look = EditorView.theme(
    {
      "&": { height: "100%", backgroundColor: "transparent", color: "var(--text)", fontSize: "var(--code)" },
      "&.cm-focused": { outline: "none" },
      ".cm-scroller": { fontFamily: "var(--mono)", lineHeight: "1.5" },
      ".cm-content": { caretColor: "var(--strong)" },
      ".cm-cursor": { borderLeftColor: "var(--strong)" },
      ".cm-gutters": { backgroundColor: "transparent", color: "var(--muted)", border: "0" },
      ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "color-mix(in srgb, var(--strong) 4%, transparent)" },
      "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": {
        backgroundColor: "color-mix(in srgb, var(--accent) 40%, transparent)",
      },
      ".cm-selectionMatch": { backgroundColor: "color-mix(in srgb, var(--accent) 20%, transparent)" },
      ".cm-ghost": { color: "var(--muted)", whiteSpace: "pre-wrap", fontStyle: "italic" },
      ".cm-ghost mark": { color: "var(--strong)", backgroundColor: "color-mix(in srgb, var(--accent) 25%, transparent)", borderRadius: "3px" },
      ".cm-panels": { backgroundColor: "var(--side)", color: "var(--text)", borderColor: "var(--rail)" },
      ".cm-panel.cm-search": { padding: "8px 32px 8px 10px" },
      ".cm-panel.cm-search input[type=checkbox]": { verticalAlign: "middle" },
      ".cm-textfield": { border: "0", backgroundColor: "var(--rail)", padding: "5px 8px", fontSize: "13px" },
      ".cm-button": { border: "0", borderRadius: "6px", backgroundImage: "none", backgroundColor: "var(--line)", padding: "5px 10px", fontSize: "13px" },
      ".cm-searchMatch": { backgroundColor: "#f0b13266" },
      ".cm-searchMatch-selected": { backgroundColor: "#f0b132aa" },
    },
  );
  // Also tells CodeMirror which of its own colors to use.
  const shades = () => [EditorView.darkTheme.of(!theme.light), syntaxHighlighting(theme.light ? defaultHighlightStyle : oneDarkHighlightStyle)];
  const shading = new Compartment();
  $effect(() => {
    const effects = shading.reconfigure(shades());
    view?.dispatch({ effects });
  });
  // The size of a character changed: lines are measured again.
  $effect(() => {
    void [theme.css["--code"], theme.css["--mono"]];
    view?.requestMeasure();
  });
  const phrases = () =>
    EditorState.phrases.of({
      Find: t("find"),
      Replace: t("replaceWith"),
      next: t("next"),
      previous: t("previous"),
      all: t("selectAll"),
      "match case": t("matchCase"),
      "by word": t("wholeWord"),
      regexp: t("regexp"),
      replace: t("replace"),
      "replace all": t("replaceAll"),
      close: t("close"),
      "Go to line": t("goToLine"),
      go: "OK",
    });

  function create(text: string) {
    const crlf = text.split("\r\n").length - 1;
    const pure = !text.replaceAll("\r\n", "").match(/[\r\n]/);
    eol = crlf && pure ? "\r\n" : "\n";
    const language = new Compartment();
    const state = EditorState.create({
      doc: text,
      extensions: [
        // Mixed line endings: the "\r" stay in the text, so that saving changes none of them.
        text.includes("\r") && !(crlf && pure) ? EditorState.lineSeparator.of("\n") : [],
        lineNumbers(),
        history(),
        drawSelection(),
        indentOnInput(),
        bracketMatching(),
        highlightActiveLine(),
        highlightActiveLineGutter(),
        highlightSelectionMatches(),
        search({ top: true }),
        shading.of(shades()),
        indentUnit.of(/^\t/m.test(text) ? "\t" : (/^ {2,8}(?=\S)/m.exec(text)?.[0] ?? "    ")),
        EditorView.contentAttributes.of({ "aria-label": doc.path }),
        ghostText,
        Prec.highest(keymap.of(ghostKeys)),
        keymap.of([
          { key: "Mod-s", run: () => (void save(), true) },
          { key: "Ctrl-Space", run: () => (ask(), true) },
          { key: "Alt-\\", run: () => (ask(), true) },
          { key: "Escape", run: cancel },
          ...searchKeymap,
          ...historyKeymap,
          ...defaultKeymap,
          indentWithTab,
        ]),
        look,
        phrases(),
        language.of([]),
        EditorView.updateListener.of(changed),
      ],
    });
    saved = state.doc;
    view = new EditorView({ state, parent: host });
    LanguageDescription.matchFilename(languages, doc.name)
      ?.load()
      .then((l) => view?.dispatch({ effects: language.reconfigure(l) }), onerror);
  }

  function changed(u: ViewUpdate) {
    if (!u.docChanged && !u.selectionSet) return;
    if (u.docChanged) doc.dirty = !u.state.doc.eq(saved);
    cancel();
    const line = u.transactions.some((tr) => {
      if (!tr.isUserEvent("input") || tr.isUserEvent("input.paste") || tr.isUserEvent("input.complete")) return false;
      let found = false;
      tr.changes.iterChanges((_a, _b, _c, _d, text) => (found ||= text.lines > 1));
      return found;
    });
    // Several new lines in a row make one request.
    if (line && docs.auto && !isPrivate) timer = setTimeout(ask, 200);
  }

  /** True if a request was waiting. */
  function cancel() {
    clearTimeout(timer);
    note = "";
    if (!waiting) return false;
    waiting = false;
    asking++;
    api.cancelCompletion().catch(onerror);
    return true;
  }
  async function ask() {
    if (!view) return;
    cancel();
    if (isPrivate) return void (note = t("privateFile"));
    const { state } = view;
    const { main } = state.selection;
    if (!main.empty) return;
    const turn = ++asking;
    waiting = true;
    note = t("completing");
    try {
      const before = state.sliceDoc(Math.max(0, main.head - BEFORE), main.head);
      const s = await api.complete(doc.project, doc.worktree, doc.path, before, state.sliceDoc(main.head, main.head + AFTER));
      if (turn !== asking) return;
      waiting = false;
      note = s.text ? t("suggestedBy", { name: s.name }) : t("noSuggestion");
      view.dispatch({ effects: suggest(main.head, s.text) });
    } catch (e) {
      if (turn !== asking) return;
      waiting = false;
      note = String(e);
    }
  }

  function replace(text: string, version: string) {
    if (!view) return;
    const next = view.state.toText(text);
    const [a, b] = [view.state.doc.toString(), next.toString()];
    // Only what differs, so that the cursor and the scroll stay in place.
    let from = 0;
    while (from < a.length && from < b.length && a[from] === b[from]) from++;
    let end = 0;
    while (end < a.length - from && end < b.length - from && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
    known = version;
    saved = next;
    disk = null;
    view.dispatch({ changes: { from, to: a.length - end, insert: next.slice(from, b.length - end) } });
    doc.dirty = !view.state.doc.eq(saved);
  }

  async function check() {
    if (saving) return;
    const turn = ++reading;
    const c = await api.readFile(doc.worktree, doc.path, known);
    if (turn !== reading || saving) return;
    failed = "";
    if (c.state === "same") disk = null;
    else if (c.state === "missing") {
      if (view) disk = "missing";
      else failed = t("fileGone");
    } else if (c.state === "unsupported") {
      // An open file stays on screen; saving over it will ask first.
      if (!view) failed = t("cannotEdit");
    } else {
      isPrivate = c.private;
      if (!view) {
        create(c.text);
        known = c.version;
      } else if (doc.dirty) disk = c;
      else replace(c.text, c.version);
    }
  }
  $effect(() => {
    void tick;
    if (shown)
      untrack(check).catch((e) => {
        // Unreadable now, for instance binary: what is on screen stays, and saving will refuse.
        if (!view) failed = String(e);
      });
  });

  async function save() {
    if (!view || saving) return false;
    const text = view.state.doc;
    saving = true;
    reading++;
    let version: string | null = null;
    try {
      version = await api.writeFile(doc.worktree, doc.path, text.toString().replaceAll("\n", eol), known);
    } catch (e) {
      onerror(e);
      return false;
    } finally {
      saving = false;
    }
    if (!version) {
      await check().catch(onerror);
      return false;
    }
    known = version;
    saved = text;
    disk = null;
    doc.dirty = !view.state.doc.eq(saved);
    return true;
  }
  // svelte-ignore state_referenced_locally
  doc.save = save;

  function loadDisk() {
    if (disk && disk !== "missing") replace(disk.text, disk.version);
  }
  function keepMine() {
    known = disk && disk !== "missing" ? disk.version : null;
    disk = null;
    save();
  }

  $effect(() => {
    if (!view || !shown) return;
    const go = doc.goto;
    if (go) {
      doc.goto = null;
      const { from } = view.state.doc.line(Math.min(go.line, view.state.doc.lines));
      view.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(from, { y: "center" }) });
    }
    view.requestMeasure();
    view.focus();
  });
  onDestroy(() => {
    cancel();
    view?.destroy();
  });
</script>

<div class="editor" hidden={!shown}>
  <div class="bar">
    <div class="what">
      <div class="cut path" title={doc.path}>{doc.path}</div>
      <small class="cut muted" title={note} role="status">{note}</small>
    </div>
    <label title={t("autoHelp")}><input type="checkbox" bind:checked={docs.auto} />{t("auto")}</label>
    <button class="primary" disabled={!doc.dirty || saving || !!disk} onclick={save}>{t("save")}</button>
  </div>
  {#if disk}
    <div class="notice" role="alert">
      <span>{t(disk === "missing" ? "fileGone" : "fileChanged")}</span>
      {#if disk !== "missing"}
        <button class="quiet" onclick={loadDisk}>{t("reload")}</button>
      {/if}
      <button class="quiet" onclick={keepMine}>{t(disk === "missing" ? "recreate" : "keepMine")}</button>
    </div>
  {/if}
  {#if failed}<p class="muted">{failed}</p>{/if}
  <div class="host" bind:this={host}></div>
</div>

<style>
  .editor {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .editor[hidden] {
    display: none;
  }
  .bar,
  .notice {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 12px;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 12px;
  }
  .path {
    font-weight: 500;
    color: var(--strong);
  }
  small {
    flex: 0 1 auto;
    min-width: 60px;
  }
  label {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .bar .primary {
    flex: none;
    height: 30px;
  }
  .notice {
    background: var(--line);
    color: var(--strong);
  }
  .notice {
    flex-wrap: wrap;
  }
  .notice span {
    flex: 1 1 220px;
  }
  .notice button {
    height: 30px;
  }
  p {
    padding: 0 16px;
  }
  .host {
    flex: 1;
    min-height: 0;
    user-select: text;
  }
</style>
