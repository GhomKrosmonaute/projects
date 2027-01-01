<script lang="ts">
  import Ask from "./Ask.svelte";
  import Badge from "./Badge.svelte";
  import Changes from "./Changes.svelte";
  import CommitView from "./CommitView.svelte";
  import Confirm from "./Confirm.svelte";
  import Conflicts from "./Conflicts.svelte";
  import Editor from "./Editor.svelte";
  import Empty from "./Empty.svelte";
  import Files from "./Files.svelte";
  import Graph from "./Graph.svelte";
  import Icon from "./Icon.svelte";
  import Menu from "./Menu.svelte";
  import NewWorktree from "./NewWorktree.svelte";
  import RemoveWorktree from "./RemoveWorktree.svelte";
  import Splitter from "./Splitter.svelte";
  import Terminal from "./Terminal.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { onDestroy } from "svelte";
  import type { MenuAt, Prompt, Question } from "./lib/actions";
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
  import { Chat, chats, isLive, stateKey } from "./lib/chats.svelte";
  import { Doc, docs } from "./lib/docs.svelte";
  import { t } from "./lib/i18n.svelte";
  import { commitActions, groupActions, pendingActions, refActions, short, type Context } from "./lib/history";
  import { LEVELS, modelName } from "./lib/models.svelte";
  import { panels } from "./lib/panels.svelte";

  let { project, visible, onerror }: { project: Project; visible: boolean; onerror: (e: unknown) => void } = $props();

  const PAGE = 300;
  let repo = $state.raw<RepoState>({ worktrees: [], commits: [], status: null, progress: null });
  // svelte-ignore state_referenced_locally
  let selected = $state(project.path);
  let limit = $state(PAGE);
  /** Commits, and comparisons of two commits. */
  let opened = $state<{ id: string; hash: string; from?: string; title: string; commit: Commit }[]>([]);
  /** Empty: the first agent of the worktree, or else its changes. */
  let tab = $state("");
  // In a narrow window, it would leave no room for the work itself.
  let showGraph = $state(innerWidth >= 1000);
  let running = $state("");
  let creating = $state<string | null>(null);
  let removing = $state<{ worktree: Worktree; risk: Removal } | null>(null);

  const current = $derived(repo.worktrees.find((w) => w.path === selected) ?? repo.worktrees[0]);
  const branches = $derived(
    repo.commits.flatMap((c) => c.refs.filter((r) => r.kind !== "tag" && r.kind !== "stash").map((r) => r.name)),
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
  let prompt = $state.raw<Prompt | null>(null);
  let menuAt = $state.raw<MenuAt | null>(null);
  let menu = $state<HTMLDetailsElement>();
  /** For the agents launched from the menu; empty: as in the settings. */
  let level = $state("");
  let left = $state<HTMLElement>();
  let right = $state<HTMLElement>();
  /** The agent that runs here: the one on screen, or else the last launched. */
  const live = $derived(here.find((c) => c.entry.id === shown && isLive(c)) ?? here.findLast(isLive));
  const writer = $derived(live ?? here.at(-1) ?? options[0]);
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
  /** The conversation stays, ready to be resumed. */
  function stop(chat: Chat) {
    act(async () => {
      await api.stopAgent(chat.entry.id);
      chat.entry.ended = true;
      chat.now = { state: "exited" };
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
  let tabRoom = $state(0);
  $effect(() => {
    if (shown && visible && tabRoom) tabBar.querySelector(".on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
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

  const context = $derived<Context>({
    project,
    repo,
    worktree: selected,
    run: (op) => act(() => api.history(selected, op)),
    checkout: (target) => void act(() => api.checkout(selected, target)),
    select: (worktree) => (selected = worktree),
    newWorktree: (base) => (creating = base),
    compare: (from, to) => {
      const id = `${from.hash}..${to.hash}`;
      if (!opened.some((o) => o.id === id)) opened.push({ id, hash: to.hash, from: from.hash, title: `${short(from.hash)} → ${short(to.hash)}`, commit: to });
      tab = id;
    },
    copy,
    ask: (q) => (question = q),
    prompt: (p) => (prompt = p),
    onerror,
  });
  const actionsFor = (c: Commit) => (c.hash ? commitActions(context, c) : pendingActions(context, () => (tab = "changes")));

  let note = $state("");
  let noteTimer: ReturnType<typeof setTimeout>;
  function copy(text: string) {
    navigator.clipboard.writeText(text).then(() => {
      note = t("copied", { text: text.split("\n")[0] });
      clearTimeout(noteTimer);
      noteTimer = setTimeout(() => (note = ""), 1800);
    }, onerror);
  }

  function push() {
    const { ahead = 0, behind = 0 } = repo.status ?? {};
    if (!ahead || !behind) return network("push");
    // Git would refuse: the history was rewritten, here or there.
    question = {
      title: t("forceTitle"),
      text: t("forceText", { count: String(behind) }),
      answers: [
        {
          label: t("forceYes"),
          kind: "danger-button",
          run: async () => {
            running = "push";
            await context.run({ op: "force_push" });
            running = "";
          },
        },
      ],
    };
  }

  function open(c: Commit) {
    if (!opened.some((o) => o.id === c.hash)) opened.push({ id: c.hash, hash: c.hash, title: c.subject, commit: c });
    tab = c.hash;
  }
  function close(id: string) {
    opened = opened.filter((o) => o.id !== id);
    if (tab === id) tab = opened.at(-1)?.id ?? "changes";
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

<div class={["project", showGraph && "with-graph"]} style:--left={panels.css("left")} style:--right={panels.css("right")}>
  <aside class="left" bind:this={left}>
    <h2>{t("worktrees")}</h2>
    {#each repo.worktrees as w, i (w.path)}
      <div class={["item", w === current && "on"]}>
        <button class="name" disabled={w.missing} title={w.path} onclick={() => (selected = w.path)}>
          <Icon name="branch" />
          <span class="cut">{w.branch ?? `${w.head.slice(0, 7)} (${t("detached")})`}</span>
          {#if w.missing}<small>{t("missing")}</small>{/if}
        </button>
        {#if i > 0}
          <button class="icon" title={t("remove")} aria-label={`${t("remove")} ${w.branch ?? w.path}`} onclick={() => askRemoval(w)}
            ><Icon name="close" size={14} /></button
          >
        {/if}
      </div>
      {#each list.filter((c) => c.entry.worktree === w.path) as c (c.entry.id)}
        <button
          class={["agent", shown === c.entry.id && "on"]}
          title={`${c.name}: ${t(stateKey(c.now))}\n${c.title || t("newConversation")}`}
          onclick={() => show(c)}
        >
          <Badge agent={c.agent} name={c.name} state={c.now.state} />
          <span class="what">
            <span class="cut">{c.title || t("newConversation")}</span>
            <small class="cut">{c.name}, {t(stateKey(c.now))}</small>
          </span>
        </button>
      {/each}
    {/each}
    <button class="quiet add" onclick={() => (creating = current?.branch ?? current?.head ?? "HEAD")}
      ><Icon name="plus" />{t("newWorktree")}</button
    >
  </aside>
  <Splitter side="left" panel={left} />

  <section>
    <div class="top">
      <div class="tabs" bind:this={tabBar} bind:clientWidth={tabRoom} onwheel={(e) => (tabBar.scrollLeft += e.deltaY)}>
        {#each here as c (c.entry.id)}
          <div class={["tab", shown === c.entry.id && "on"]}>
            <button class="label" title={c.title} onclick={() => (tab = c.entry.id)}>
              <Badge agent={c.agent} name={c.name} state={c.now.state} size={18} /><span class="cut">{c.name}</span>
            </button>
            <button class="icon" title={t("closeAgent")} aria-label={`${t("closeAgent")} ${c.name}`} onclick={() => closeChat(c)}
              ><Icon name="close" size={14} /></button
            >
          </div>
        {/each}
        <button class={["tab", shown === "changes" && "on"]} onclick={() => (tab = "changes")}>
          <Icon name="changes" />{t("changes")}
          {#if repo.status?.changes.length}<span class="count">{repo.status.changes.length}</span>{/if}
        </button>
        <button class={["tab", shown === "files" && "on"]} onclick={() => (tab = "files")}><Icon name="folder" />{t("files")}</button>
        {#each files.filter((d) => d.worktree === current?.path) as d (d.id)}
          <div class={["tab", shown === d.id && "on"]}>
            <button class="label" title={d.path} onclick={() => (tab = d.id)}>
              {#if d.dirty}<i class="dirty" title={t("unsavedTitle")}></i>{:else}<Icon name="file" />{/if}
              <span class="cut">{d.name}</span>
            </button>
            <button class="icon" title={t("close")} aria-label={`${t("close")} ${d.name}`} onclick={() => closeFile(d)}><Icon name="close" size={14} /></button>
          </div>
        {/each}
        {#each opened as c (c.id)}
          <div class={["tab", shown === c.id && "on"]}>
            <button class="label" title={c.title} onclick={() => (tab = c.id)}>
              <Icon name="commit" /><span class="cut">{c.title}</span>
            </button>
            <button class="icon" title={t("close")} aria-label={`${t("close")} ${c.title}`} onclick={() => close(c.id)}
              ><Icon name="close" size={14} /></button
            >
          </div>
        {/each}
      </div>
      <div class="side">
        {#if options.length}
          <div class="launch">
            {#if live}
              <button class="primary stop" title={`${t("stopAgent")} ${live.name}`} onclick={() => stop(live)}><Icon name="stop" size={14} /><span>{t("stopAgent")} {live.name}</span></button>
            {:else}
              <button class="primary" title={`${t("launch")} ${options[0].name}`} onclick={() => launch(options[0])}><Icon name="play" size={14} /><span>{t("launch")} {options[0].name}</span></button>
            {/if}
            <details bind:this={menu} onfocusout={(e) => {
              if (!e.currentTarget.contains(e.relatedTarget as Node)) e.currentTarget.open = false;
            }}>
              <summary class={["primary", live && "stop"]} title={t("launchOther")} aria-label={t("launchOther")}><Icon name="chevron" /></summary>
              <div class="menu">
                <div class="levels" role="group" aria-label={t("level")}>
                  {#each ["", ...LEVELS] as l}
                    <button aria-pressed={level === l} onclick={() => (level = l)}>{l ? modelName(l) : t("levelDefault")}</button>
                  {/each}
                </div>
                {#each options as o}
                  <button onclick={() => launch(level ? { agent: o.agent, model: level } : o)}><Badge agent={o.agent} name={o.name} />{o.name} {#if level || o.model}<small class="muted">{modelName(level || o.model!)}</small>{/if}</button>
                {/each}
              </div>
            </details>
          </div>
        {:else}
          <small class="muted">{t("noAgent")}</small>
        {/if}
        {#if !showGraph}
          <button class="icon" title={t("showGraph")} aria-label={t("showGraph")} onclick={() => (showGraph = true)}><Icon name="panel" /></button>
        {/if}
      </div>
    </div>
    {#if repo.status && (repo.progress || repo.status.changes.some((c) => c.kind === "conflict"))}
      <Conflicts progress={repo.progress} status={repo.status} run={context.run} ask={context.ask} onopen={edit} />
    {/if}
    <div class="views">
      <div class="view" hidden={shown !== "changes"}>
        {#if repo.status && current}
          <!-- A message or a selection belongs to one worktree. -->
          {#key current.path}
            <Changes project={project.path} {writer} worktree={current.path} status={repo.status} {tick} {act} onopen={edit} {onerror} />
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
          {#if !shownFile}<Empty icon="edit" text={t("pickToEdit")} />{/if}
          {#each files as d (d.id)}
            <Editor doc={d} shown={visible && d === shownFile} {tick} {onerror} />
          {/each}
        </div>
      </div>
      {#each opened as c (c.id)}
        <div class="view" hidden={shown !== c.id}>
          <CommitView
            repo={project.path}
            hash={c.hash}
            from={c.from}
            title={c.title}
            actions={actionsFor(repo.commits.find((o) => o.hash === c.hash) ?? c.commit)}
            oncopy={copy}
            onmenu={(m) => (menuAt = m)}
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
    <Splitter side="right" panel={right} />
    <aside class="right" bind:this={right}>
      <div class="bar">
        <button class="quiet" disabled={!!running} onclick={() => network("fetch")}><Icon name="fetch" />{t("fetch")}</button>
        <button class="quiet" disabled={!!running || !repo.status?.upstream} onclick={() => network("pull")}>
          <Icon name="pull" />{t("pull")}
          {#if repo.status?.behind}<span class="count">{repo.status.behind}</span>{/if}
        </button>
        <button class="quiet" disabled={!!running || !current?.branch} onclick={push}>
          <Icon name="push" />{t("push")}
          {#if repo.status?.ahead}<span class="count">{repo.status.ahead}</span>{/if}
        </button>
        <button class="icon end" title={t("hideGraph")} aria-label={t("hideGraph")} onclick={() => (showGraph = false)}
          ><Icon name="panel" /></button
        >
      </div>
      <Graph
        commits={repo.commits}
        worktrees={repo.worktrees}
        current={current?.path ?? ""}
        more={repo.commits.filter((c) => c.hash).length >= limit}
        changes={repo.status?.changes ?? []}
        actions={actionsFor}
        refActions={(r, c) => refActions(context, r, c)}
        groupActions={(commits) => groupActions(context, commits)}
        onmenu={(m) => (menuAt = m)}
        oncopy={copy}
        onpending={() => (tab = "changes")}
        onopen={open}
        onmore={() => (limit += PAGE)}
      />
    </aside>
  {/if}
</div>

{#if question}
  <Confirm {question} onclose={() => (question = null)} />
{/if}
{#if prompt}
  <Ask {prompt} onclose={() => (prompt = null)} />
{/if}
{#if menuAt}
  <Menu at={menuAt} onclose={() => (menuAt = null)} />
{/if}
{#if note}<div class="note cut" role="status">{note}</div>{/if}
{#if creating}
  <NewWorktree {project} base={creating} {branches} {act} onclose={created} />
{/if}
{#if removing}
  <RemoveWorktree {...removing} onconfirm={remove} onclose={() => (removing = null)} />
{/if}

<style>
  .note {
    position: fixed;
    z-index: 6;
    bottom: 20px;
    left: 50%;
    translate: -50%;
    max-width: 80vw;
    padding: 8px 14px;
    border-radius: 10px;
    background: var(--rail);
    color: var(--strong);
    box-shadow: var(--shade);
  }
  .project {
    height: 100%;
    display: grid;
    grid-template-columns: min(var(--left, 240px), 35%) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .with-graph {
    /* A narrower window takes from the panels, not from the work. */
    grid-template-columns:
      min(var(--left, 240px), 35%) minmax(0, 1fr)
      clamp(170px, var(--right, clamp(270px, 32vw, 480px)), 100% - min(var(--left, 240px), 35%) - 290px);
  }
  aside {
    overflow-y: auto;
    padding: 12px 10px;
    background: var(--side-bg);
  }
  .left {
    grid-area: 1 / 1;
  }
  section {
    grid-area: 1 / 2;
  }
  .right {
    grid-area: 1 / 3;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: 0;
  }
  .bar,
  .top {
    flex: none;
    display: flex;
    align-items: center;
    height: 48px;
  }
  .bar {
    gap: 6px;
    padding: 0 10px;
  }
  .bar .quiet,
  .side .primary {
    height: 30px;
    padding: 0 10px;
  }
  .end {
    margin-left: auto;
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
    height: 34px;
    border-radius: 10px;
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
  .item:not(:first-of-type) {
    margin-top: 4px;
  }
  .name {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 8px 0 10px;
    text-align: left;
  }
  .name .cut {
    flex: 1;
  }
  .item .icon,
  .tab .icon {
    width: 22px;
    height: 22px;
    margin-right: 6px;
    border-radius: 6px;
  }
  /* Takes its room only when it shows: names are long. */
  .item .icon {
    position: absolute;
    right: 0;
    opacity: 0;
  }
  .item {
    position: relative;
  }
  .item:hover .icon,
  .item .icon:focus-visible {
    opacity: 1;
    background: var(--hover);
  }
  .item:hover .name:not(:last-child) {
    padding-right: 34px;
  }
  .add {
    width: 100%;
    margin-top: 12px;
  }
  .agent {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 2px;
    padding: 5px 10px 5px 18px;
    border-radius: 10px;
    color: var(--text);
    text-align: left;
  }
  .agent:hover {
    background: var(--hover);
    --behind: var(--hover);
  }
  .agent.on {
    background: var(--hover);
    --behind: var(--hover);
    color: var(--strong);
  }
  .what {
    flex: 1;
    min-width: 0;
    display: grid;
    line-height: 1.3;
  }
  .what small {
    color: var(--muted);
  }
  small {
    flex: none;
    font-size: 12px;
  }
  .top {
    position: relative;
    z-index: 5;
    gap: 8px;
    padding-right: 10px;
    container-type: inline-size;
  }
  /* The tabs need the room more than the agent's name. */
  @container (width < 460px) {
    .launch > .primary span {
      display: none;
    }
  }
  .tabs {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 4px;
    overflow-x: auto;
    scroll-padding-inline: 28px;
    padding: 0 28px 0 10px;
    scrollbar-width: none;
    /* Tabs fade out where more of them wait. */
    mask: linear-gradient(90deg, #0000, #000 10px calc(100% - 28px), #0000);
  }
  .tabs::-webkit-scrollbar {
    display: none;
  }
  .tab {
    flex: none;
    max-width: 210px;
    --behind: var(--main);
  }
  .tab:hover {
    --behind: var(--hover);
  }
  .tab.on {
    --behind: var(--line);
  }
  button.tab {
    gap: 7px;
    padding: 0 12px 0 10px;
  }
  .label {
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 5px 0 10px;
  }
  .side {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .launch {
    display: flex;
    position: relative;
  }
  .launch > .primary {
    border-radius: 8px 0 0 8px;
  }
  .side summary.primary {
    list-style: none;
    width: 30px;
    margin-left: 1px;
    padding: 0;
    border-radius: 0 8px 8px 0;
    cursor: pointer;
  }
  .menu {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 5;
    min-width: 220px;
    margin-top: 6px;
    padding: 6px;
    border-radius: 12px;
    background: var(--rail);
    box-shadow: var(--shade);
    --behind: var(--rail);
  }
  .stop {
    background: var(--line);
    color: var(--strong);
  }
  .stop:hover {
    background: var(--hover);
  }
  .menu .levels {
    display: flex;
    gap: 2px;
    margin-bottom: 6px;
    padding: 3px;
    border-radius: 9px;
    background: var(--side);
  }
  .menu .levels button {
    flex: 1;
    justify-content: center;
    padding: 4px 8px;
    border-radius: 7px;
    color: var(--muted);
  }
  .menu .levels button[aria-pressed="true"] {
    background: var(--line);
    color: var(--strong);
  }
  .menu button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    text-align: left;
    white-space: nowrap;
  }
  .menu button:hover {
    background: var(--hover);
  }
  .menu small {
    margin-left: auto;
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
  .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--sun);
    color: var(--on-sun);
    font-size: 12px;
    font-weight: 600;
    line-height: 18px;
    text-align: center;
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
  i.dirty {
    flex: none;
    width: 8px;
    height: 8px;
    margin: 0 4px;
    border-radius: 50%;
    background: var(--sun);
  }
</style>
