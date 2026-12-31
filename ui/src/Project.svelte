<script lang="ts">
  import Changes from "./Changes.svelte";
  import CommitView from "./CommitView.svelte";
  import Confirm from "./Confirm.svelte";
  import Editor from "./Editor.svelte";
  import Files from "./Files.svelte";
  import Graph from "./Graph.svelte";
  import NewWorktree from "./NewWorktree.svelte";
  import RemoveWorktree from "./RemoveWorktree.svelte";
  import Terminal from "./Terminal.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy } from "svelte";
  import type { Action, Question } from "./lib/actions";
  import {
    api,
    type Choice,
    type Commit,
    type LaunchOption,
    type Project,
    type Removal,
    type RepoState,
    type Worktree,
  } from "./lib/api";
  import { Chat, chats, stateKey } from "./lib/chats.svelte";
  import { Doc, docs } from "./lib/docs.svelte";
  import { t } from "./lib/i18n.svelte";

  let { project, visible, onerror }: { project: Project; visible: boolean; onerror: (e: unknown) => void } = $props();

  const PAGE = 300;
  let repo = $state.raw<RepoState>({ worktrees: [], commits: [], status: null });
  // svelte-ignore state_referenced_locally
  let selected = $state(project.path);
  let limit = $state(PAGE);
  let opened = $state<Commit[]>([]);
  /** Empty: the first agent of the worktree, or else its changes. */
  let tab = $state("");
  let showGraph = $state(true);
  let running = $state("");
  let creating = $state<string | null>(null);
  let removing = $state<{ worktree: Worktree; risk: Removal } | null>(null);

  const current = $derived(repo.worktrees.find((w) => w.path === selected) ?? repo.worktrees[0]);
  const branches = $derived(
    repo.commits.flatMap((c) => c.refs.filter((r) => r.kind !== "tag").map((r) => r.name)),
  );

  const list = $derived(chats.of(project.path));
  const here = $derived(list.filter((c) => c.entry.worktree === current?.path));
  const files = $derived(docs.of(project.path));
  // The tabs of another worktree are not on screen.
  const elsewhere = $derived(
    list.some((c) => c.entry.id === tab && c.entry.worktree !== current?.path) ||
      files.some((d) => d.id === tab && d.worktree !== current?.path),
  );
  const shown = $derived(!tab || elsewhere ? (here[0]?.entry.id ?? "changes") : tab);
  const shownFile = $derived(files.find((d) => d.id === shown));
  let options = $state.raw<LaunchOption[]>([]);
  let question = $state.raw<Question | null>(null);
  let menu = $state<HTMLDetailsElement>();
  /** Waits for the worktree being created. */
  let pending: Choice | null = null;
  let refusedTrust = false;

  const nameOf = (agent: string) => options.find((o) => o.agent === agent)?.name ?? agent;
  // Installed agents and settings change while the project is open.
  $effect(() => {
    if (visible) api.launchOptions(project.path).then((o) => (options = o), onerror);
  });
  // Agents resume when their project is first displayed.
  let loaded = false;
  $effect(() => {
    if (!visible || loaded) return;
    loaded = true;
    Promise.all([api.conversations(project.path), api.launchOptions(project.path)]).then(([entries, o]) => {
      options = o;
      for (const e of entries) chats.add(new Chat(e, nameOf(e.agent)));
    }, onerror);
  });
  // What the other computers changed, through the shared folder.
  const stopListening = listen("shared", () => {
    if (!loaded) return;
    api.conversations(project.path).then((entries) => {
      for (const e of entries) {
        const known = list.find((c) => c.entry.id === e.id);
        if (!known) chats.add(new Chat(e, nameOf(e.agent)));
        else if (known.now.state === "exited") [known.entry, known.title] = [e, e.title];
      }
      chats.remove((c) => c.entry.project === project.path && c.now.state === "exited" && !entries.some((e) => e.id === c.entry.id));
    }, onerror);
  });
  onDestroy(() => {
    stopListening.then((stop) => stop());
    chats.remove((c) => c.entry.project === project.path);
    docs.remove((d) => d.project === project.path);
  });

  async function start(choice: Choice, worktree: string) {
    await act(async () => {
      const entry = await api.createConversation(project.path, worktree, { agent: choice.agent, model: choice.model });
      chats.add(new Chat(entry, nameOf(entry.agent)));
      tab = entry.id;
    }, false);
  }
  async function launch(choice: Choice) {
    if (menu) menu.open = false;
    const worktree = current?.path;
    if (!worktree) return;
    const place = () => {
      if (!here.some((c) => c.now.state !== "exited")) return void start(choice, worktree);
      question = {
        title: t("sharedTitle"),
        text: t("sharedText"),
        answers: [
          { label: t("sharedYes"), run: () => start(choice, worktree) },
          {
            label: t("newWorktree"),
            kind: "primary",
            run: () => {
              pending = choice;
              creating = current?.branch ?? current?.head ?? "HEAD";
            },
          },
        ],
      };
    };
    await act(async () => {
      if (refusedTrust || (await api.trusted(project.path))) return place();
      question = {
        title: t("trustTitle"),
        text: t("trustText"),
        answers: [
          {
            label: t("trustNo"),
            run: () => {
              refusedTrust = true;
              place();
            },
          },
          { label: t("trustYes"), kind: "primary", run: () => act(() => api.trust(project.path).then(place), false) },
        ],
      };
    }, false);
  }
  function show(chat: Chat) {
    selected = chat.entry.worktree;
    tab = chat.entry.id;
  }
  function closeChat(chat: Chat) {
    const { id } = chat.entry;
    const run = () => {
      if (tab === id) tab = "";
      chats.remove((c) => c.entry.id === id);
      act(() => api.closeConversation(id), false);
    };
    if (chat.now.state !== "working") return run();
    question = {
      title: t("closeAgent"),
      text: t("closeWorking"),
      answers: [{ label: t("stopAndClose"), kind: "danger-button", run }],
    };
  }

  function edit(path: string, line?: number) {
    if (current) tab = docs.open(new Doc(project.path, current.path, path), line);
  }
  function closeFile(doc: Doc) {
    const run = () => {
      if (tab === doc.id) tab = "files";
      docs.remove((d) => d === doc);
    };
    if (!doc.dirty) return run();
    question = {
      title: t("unsavedTitle"),
      text: t("unsavedFile", { name: doc.name }),
      answers: [
        { label: t("dontSave"), kind: "danger-button", run },
        { label: t("save"), kind: "primary", run: async () => (await doc.save()) && run() },
      ],
    };
  }

  let tabBar: HTMLDivElement;
  $effect(() => {
    if (shown && visible) tabBar.querySelector(".on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  let tick = $state(0);
  let last = "";
  async function refresh() {
    const [worktree, count] = [selected, limit];
    const next = await api.repo(project.path, worktree, count);
    if (worktree !== selected || count !== limit) return;
    tick++;
    // Same content, same object: nothing is redrawn.
    const text = worktree + JSON.stringify(next);
    if (text !== last) [last, repo] = [text, next];
    if (!next.worktrees.some((w) => w.path === selected && !w.missing)) selected = project.path;
  }

  // Agents and terminals change the repository at any time.
  $effect(() => {
    void [selected, limit];
    if (!visible) return;
    let timer: ReturnType<typeof setTimeout>;
    let stopped = false;
    let failed = "";
    const loop = async () => {
      try {
        if (!document.hidden) await refresh();
        failed = "";
      } catch (e) {
        // The same failure would come back every three seconds.
        if (String(e) !== failed && !stopped) onerror(e);
        failed = String(e);
      }
      if (!stopped) timer = setTimeout(loop, 3000);
    };
    loop();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });

  /** Runs a git action, reports its failure, then shows the new state. */
  async function act(f: () => Promise<void>, reload = true) {
    try {
      await f();
      if (reload) await refresh();
      return true;
    } catch (e) {
      onerror(e);
      return false;
    }
  }
  async function network(name: "fetch" | "pull" | "push") {
    running = name;
    await act(() => api[name](selected));
    running = "";
  }

  function actionsFor(c: Commit): Action[] {
    const list: Action[] = [];
    for (const r of c.refs.filter((r) => r.kind !== "tag")) {
      const other = repo.worktrees.find((w) => w.branch === r.name && r.kind === "branch");
      if (other?.path === selected) continue;
      // Git refuses the same branch in two worktrees.
      if (other) list.push({ label: `${t("goTo")} ${r.name}`, run: () => (selected = other.path) });
      else list.push({ label: `${t("checkout")} ${r.name}`, run: () => act(() => api.checkout(selected, r.name)) });
    }
    list.push({ label: t("checkoutCommit"), run: () => act(() => api.checkout(selected, c.hash)) });
    list.push({ label: t("newWorktreeHere"), run: () => (creating = c.hash) });
    return list;
  }

  function open(c: Commit) {
    if (!opened.some((o) => o.hash === c.hash)) opened.push(c);
    tab = c.hash;
  }
  function close(hash: string) {
    opened = opened.filter((o) => o.hash !== hash);
    if (tab === hash) tab = opened.at(-1)?.hash ?? "changes";
  }

  async function created(branch?: string) {
    creating = null;
    const w = branch && repo.worktrees.find((w) => w.branch === branch);
    const choice = pending;
    pending = null;
    if (!w) return;
    selected = w.path;
    if (choice) await start(choice, w.path);
  }
  async function askRemoval(w: Worktree) {
    if (files.some((d) => d.dirty && d.worktree === w.path)) return onerror(t("unsavedFirst"));
    await act(async () => {
      const risk = w.missing ? { changes: 0, unpushed: 0, ignored: [] } : await api.removal(w.path);
      removing = { worktree: w, risk };
    }, false);
  }
  function remove() {
    const { worktree: w, risk } = removing!;
    removing = null;
    if (selected === w.path) selected = project.path;
    // Forced only for the losses just confirmed: git refuses if files changed since.
    act(async () => {
      await api.removeWorktree(project.path, w.path, risk.changes > 0);
      chats.remove((c) => c.entry.worktree === w.path);
      docs.remove((d) => d.worktree === w.path);
    });
  }
</script>

<div class={["project", showGraph && "with-graph"]}>
  <aside>
    <h2>{t("worktrees")}</h2>
    {#each repo.worktrees as w, i (w.path)}
      <div class={["item", w === current && "on"]}>
        <button class="name" disabled={w.missing} title={w.path} onclick={() => (selected = w.path)}>
          <span class="cut">{w.branch ?? `${w.head.slice(0, 7)} (${t("detached")})`}</span>
          {#if w.missing}<small>{t("missing")}</small>{/if}
        </button>
        {#if i > 0}
          <button class="x" title={t("remove")} aria-label={`${t("remove")} ${w.branch ?? w.path}`} onclick={() => askRemoval(w)}
            >×</button
          >
        {/if}
      </div>
      {#each list.filter((c) => c.entry.worktree === w.path) as c (c.entry.id)}
        <button
          class={["agent", shown === c.entry.id && "on"]}
          title={`${c.name}: ${t(stateKey(c.now))}\n${c.title || t("newConversation")}`}
          onclick={() => show(c)}
        >
          <i class={c.now.state}></i>
          <span class="cut">{c.title || c.name}</span>
          <small>{t(stateKey(c.now))}</small>
        </button>
      {/each}
    {/each}
    <button class="quiet add" onclick={() => (creating = current?.branch ?? current?.head ?? "HEAD")}
      >+ {t("newWorktree")}</button
    >
  </aside>

  <section>
    <div class="top">
      <div class="tabs" bind:this={tabBar} onwheel={(e) => (tabBar.scrollLeft += e.deltaY)}>
        {#each here as c (c.entry.id)}
          <div class={["tab", shown === c.entry.id && "on"]}>
            <button class="cut" title={c.title} onclick={() => (tab = c.entry.id)}>
              <i class={c.now.state}></i>
              {c.name}
            </button>
            <button class="x" title={t("closeAgent")} aria-label={`${t("closeAgent")} ${c.name}`} onclick={() => closeChat(c)}
              >×</button
            >
          </div>
        {/each}
        <button class={["tab", shown === "changes" && "on"]} onclick={() => (tab = "changes")}>
          {t("changes")}
          {#if repo.status?.changes.length}<span class="count">{repo.status.changes.length}</span>{/if}
        </button>
        <button class={["tab", shown === "files" && "on"]} onclick={() => (tab = "files")}>{t("files")}</button>
        {#each files.filter((d) => d.worktree === current?.path) as d (d.id)}
          <div class={["tab", shown === d.id && "on"]}>
            <button class="cut" title={d.path} onclick={() => (tab = d.id)}>
              {#if d.dirty}<i class="dirty" title={t("unsavedTitle")}></i>{/if}
              {d.name}
            </button>
            <button class="x" title={t("close")} aria-label={`${t("close")} ${d.name}`} onclick={() => closeFile(d)}>×</button>
          </div>
        {/each}
        {#each opened as c (c.hash)}
          <div class={["tab", shown === c.hash && "on"]}>
            <button class="cut" title={c.subject} onclick={() => (tab = c.hash)}>{c.subject}</button>
            <button class="x" title={t("close")} aria-label={`${t("close")} ${c.subject}`} onclick={() => close(c.hash)}
              >×</button
            >
          </div>
        {/each}
      </div>
      <div class="side">
        {#if options.length}
          <div class="launch">
            <button class="primary" onclick={() => launch(options[0])}>{t("launch")} {options[0].name}</button>
            <details bind:this={menu} onfocusout={(e) => {
              if (!e.currentTarget.contains(e.relatedTarget as Node)) e.currentTarget.open = false;
            }}>
              <summary class="primary" title={t("launchOther")} aria-label={t("launchOther")}>▾</summary>
              <div class="menu">
                {#each options as o}
                  <button onclick={() => launch(o)}>{o.name} {#if o.model}<small class="muted">{o.model}</small>{/if}</button>
                {/each}
              </div>
            </details>
          </div>
        {:else}
          <small class="muted">{t("noAgent")}</small>
        {/if}
        {#if !showGraph}<button class="quiet" onclick={() => (showGraph = true)}>{t("showGraph")}</button>{/if}
      </div>
    </div>
    <div class="views">
      <div class="view" hidden={shown !== "changes"}>
        {#if repo.status && current}
          <!-- A message or a selection belongs to one worktree. -->
          {#key current.path}
            <Changes worktree={current.path} status={repo.status} {tick} {act} onopen={edit} {onerror} />
          {/key}
        {/if}
      </div>
      <!-- The tree stays beside the open file. -->
      <div class="view split" hidden={shown !== "files" && !shownFile}>
        {#if current && !current.missing}
          {#key current.path}
            <Files
              worktree={current.path}
              current={shownFile?.path ?? ""}
              visible={visible && (shown === "files" || !!shownFile)}
              {tick}
              onopen={edit}
              {onerror}
            />
          {/key}
        {/if}
        <div class="open">
          {#if !shownFile}<p class="muted">{t("pickToEdit")}</p>{/if}
          {#each files as d (d.id)}
            <Editor doc={d} shown={visible && d === shownFile} {tick} {onerror} />
          {/each}
        </div>
      </div>
      {#each opened as c (c.hash)}
        <div class="view" hidden={shown !== c.hash}>
          <CommitView
            repo={project.path}
            hash={c.hash}
            actions={actionsFor(repo.commits.find((o) => o.hash === c.hash) ?? c)}
            {onerror}
          />
        </div>
      {/each}
      {#each list as c (c.entry.id)}
        <Terminal chat={c} shown={visible && shown === c.entry.id} {onerror} />
      {/each}
    </div>
  </section>

  {#if showGraph}
    <aside class="right">
      <div class="bar">
        <button class="quiet" disabled={!!running} onclick={() => network("fetch")}>{t("fetch")}</button>
        <button class="quiet" disabled={!!running || !repo.status?.upstream} onclick={() => network("pull")}>
          {t("pull")}
          {#if repo.status?.behind}<span class="count">{repo.status.behind}</span>{/if}
        </button>
        <button class="quiet" disabled={!!running || !current?.branch} onclick={() => network("push")}>
          {t("push")}
          {#if repo.status?.ahead}<span class="count">{repo.status.ahead}</span>{/if}
        </button>
        <button class="quiet end" title={t("hideGraph")} aria-label={t("hideGraph")} onclick={() => (showGraph = false)}
          >»</button
        >
      </div>
      <Graph
        commits={repo.commits}
        worktrees={repo.worktrees}
        current={current?.path ?? ""}
        more={repo.commits.length >= limit}
        actions={actionsFor}
        onopen={open}
        onmore={() => (limit += PAGE)}
      />
    </aside>
  {/if}
</div>

{#if question}
  <Confirm {question} onclose={() => (question = null)} />
{/if}
{#if creating}
  <NewWorktree {project} base={creating} {branches} {act} onclose={created} />
{/if}
{#if removing}
  <RemoveWorktree {...removing} onconfirm={remove} onclose={() => (removing = null)} />
{/if}

<style>
  .project {
    height: 100%;
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
  }
  .with-graph {
    grid-template-columns: 220px minmax(0, 1fr) clamp(260px, 32vw, 460px);
  }
  aside {
    overflow-y: auto;
    padding: 12px 8px;
    background: var(--side);
  }
  .right {
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: 0;
  }
  .bar,
  .tabs {
    flex: none;
    display: flex;
    align-items: center;
    height: 42px;
    padding: 0 8px;
    border-bottom: 1px solid var(--rail);
  }
  .end {
    margin-left: auto;
    white-space: nowrap;
  }
  h2 {
    margin: 4px 8px 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
  }
  .item,
  .tab {
    display: flex;
    align-items: center;
    border-radius: 4px;
    color: var(--muted);
  }
  .item:hover,
  .tab:hover {
    background: var(--hover);
    color: var(--text);
  }
  .item.on,
  .tab.on {
    background: var(--line);
    color: var(--strong);
  }
  .name {
    flex: 1;
    min-width: 0;
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 10px;
    text-align: left;
  }
  .x {
    flex: none;
    width: 22px;
    height: 22px;
    margin-right: 4px;
    line-height: 1;
  }
  .item .x {
    opacity: 0;
  }
  .item:hover .x,
  .x:focus-visible {
    opacity: 1;
  }
  .x:hover {
    background: var(--rail);
  }
  .add {
    width: 100%;
    margin-top: 4px;
    text-align: left;
  }
  .agent {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 10px 5px 20px;
    color: var(--muted);
    text-align: left;
  }
  .agent .cut {
    flex: 1;
  }
  .agent:hover {
    background: var(--hover);
  }
  .agent.on {
    color: var(--strong);
  }
  small {
    flex: none;
  }
  i {
    flex: none;
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
  }
  i.working {
    background: #4fb477;
  }
  i.idle {
    background: var(--accent);
  }
  i.trust,
  i.waiting {
    background: #f0b232;
  }
  i.exited {
    background: none;
    box-shadow: inset 0 0 0 2px var(--muted);
  }
  .top {
    flex: none;
    display: flex;
    height: 42px;
    border-bottom: 1px solid var(--rail);
  }
  .top .tabs {
    flex: 1;
    min-width: 0;
    border: 0;
  }
  .side {
    flex: none;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 8px;
  }
  .launch {
    display: flex;
    position: relative;
  }
  .launch > .primary {
    padding: 5px 12px;
    border-radius: 4px 0 0 4px;
  }
  summary.primary {
    list-style: none;
    margin-left: 1px;
    padding: 5px 8px;
    border-radius: 0 4px 4px 0;
    cursor: pointer;
  }
  .menu {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 5;
    min-width: 180px;
    margin-top: 4px;
    padding: 6px;
    border-radius: 6px;
    background: var(--rail);
    box-shadow: 0 4px 16px #0008;
  }
  .menu button {
    width: 100%;
    padding: 6px 10px;
    text-align: left;
  }
  .menu button:hover {
    background: var(--hover);
  }
  .views {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  section {
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .tabs {
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  .tab {
    flex: none;
    max-width: 200px;
  }
  button.tab,
  .tab button.cut {
    padding: 5px 10px;
  }
  button.tab {
    flex: none;
    gap: 6px;
  }
  .count {
    padding: 0 6px;
    border-radius: 8px;
    background: var(--accent);
    color: #fff;
    font-size: 12px;
  }
  .view {
    height: 100%;
    overflow-y: auto;
  }
  .split:not([hidden]) {
    display: grid;
    grid-template-columns: minmax(160px, 240px) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    overflow: hidden;
  }
  .open {
    min-height: 0;
  }
  .open p {
    padding: 0 16px;
  }
  i.dirty {
    background: var(--strong);
  }
</style>
