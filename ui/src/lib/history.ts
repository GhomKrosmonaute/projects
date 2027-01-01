//! What can be done to one commit, to several, to a branch, a tag or a stash.
import type { Action, Prompt, Question } from "./actions";
import { api, type Commit, type HistoryOp, type Project, type Ref, type RepoState } from "./api";
import { t } from "./i18n.svelte";

export interface Context {
  project: Project;
  repo: RepoState;
  /** Path of the selected worktree. */
  worktree: string;
  /** Runs, reports a failure, shows the new state. */
  run: (op: HistoryOp) => Promise<boolean>;
  checkout: (target: string) => void;
  select: (worktree: string) => void;
  newWorktree: (base: string) => void;
  compare: (from: Commit, to: Commit) => void;
  copy: (text: string) => void;
  ask: (q: Question) => void;
  prompt: (p: Prompt) => void;
  onerror: (e: unknown) => void;
}

export const short = (hash: string) => hash.slice(0, 8);

/** The commits of the current branch, among those loaded. */
function ownCommits({ repo, worktree }: Context) {
  const parents = new Map(repo.commits.map((c) => [c.hash, c.parents]));
  const own = new Set<string>();
  const left = [repo.worktrees.find((w) => w.path === worktree)?.head ?? ""];
  while (left.length) {
    const hash = left.pop()!;
    if (own.has(hash) || !parents.has(hash)) continue;
    own.add(hash);
    left.push(...parents.get(hash)!);
  }
  return own;
}

const branchOf = ({ repo, worktree }: Context) => repo.worktrees.find((w) => w.path === worktree)?.branch;
const isStash = (c: Commit) => c.refs.some((r) => r.kind === "stash");

function link({ project }: Context, hash: string) {
  const host = project.remote?.split("/")[0];
  const path = { "github.com": "commit", "codeberg.org": "commit", "gitlab.com": "-/commit", "bitbucket.org": "commits" }[host ?? ""];
  return path && `https://${project.remote}/${path}/${hash}`;
}

/** Others may have commits built on the ones about to be replaced. */
async function rewrite(x: Context, oldest: string, go: () => void) {
  try {
    if (!(await api.published(x.project.path, oldest))) return go();
    x.ask({
      title: t("rewriteTitle"),
      text: t("rewriteText"),
      answers: [{ label: t("rewriteYes"), kind: "danger-button", run: go }],
    });
  } catch (e) {
    x.onerror(e);
  }
}

const confirm = (x: Context, title: string, text: string, label: string, op: HistoryOp) =>
  x.ask({ title, text, answers: [{ label, kind: "danger-button", run: () => void x.run(op) }] });

export function refActions(x: Context, r: Ref, c: Commit): Action[] {
  const current = branchOf(x);
  const values = { name: r.name, branch: current ?? "HEAD" };
  const copy = { label: t("copyName"), run: () => x.copy(r.name), apart: true };
  if (r.kind === "stash")
    return [
      { label: t("stashPop"), run: () => x.run({ op: "stash_pop", hash: c.hash }) },
      { label: t("stashApply"), run: () => x.run({ op: "stash_apply", hash: c.hash }) },
      { label: t("stashDrop"), danger: true, apart: true, run: () => confirm(x, t("stashDrop"), t("stashDropText", { name: c.subject }), t("stashDrop"), { op: "stash_drop", hash: c.hash }) },
    ];
  if (r.kind === "tag")
    return [
      { label: t("pushTag"), run: () => x.run({ op: "push_tag", name: r.name }) },
      copy,
      { label: t("deleteTag"), danger: true, run: () => confirm(x, t("deleteTag"), t("deleteTagText", values), t("deleteTag"), { op: "delete_tag", name: r.name }) },
    ];
  const list: Action[] = [];
  // Checking out a remote branch gives its local one, when there is one.
  const local = r.kind === "branch" ? r.name : r.name.slice(r.name.indexOf("/") + 1);
  const holder = x.repo.worktrees.find((w) => w.branch === local);
  const exists = holder || x.repo.commits.some((o) => o.refs.some((b) => b.kind === "branch" && b.name === local));
  const target = exists ? local : r.name;
  const here = holder?.path === x.worktree;
  // Git refuses the same branch in two worktrees.
  if (holder && !here) list.push({ label: `${t("goTo")} ${local}`, main: true, run: () => x.select(holder.path) });
  else if (!here) list.push({ label: `${t("checkout")} ${target}`, main: true, run: () => x.checkout(target) });
  if (!here || r.kind === "remote") {
    list.push({ label: t("mergeInto", values), run: () => x.run({ op: "merge", target: r.name }) });
    list.push({
      label: t("rebaseOnto", values),
      run: () => {
        const own = ownCommits(x);
        const theirs = ownCommits({ ...x, worktree: "", repo: { ...x.repo, worktrees: [{ path: "", branch: null, head: c.hash, missing: false }] } });
        const oldest = x.repo.commits.findLast((o) => own.has(o.hash) && !theirs.has(o.hash));
        const go = () => void x.run({ op: "rebase", onto: r.name });
        if (oldest) rewrite(x, oldest.hash, go);
        else go();
      },
    });
  }
  list.push(copy);
  if (r.kind === "branch") {
    list.push({
      label: t("renameBranch"),
      run: () => x.prompt({ title: t("renameBranch"), label: t("branch"), value: r.name, ok: t("rename"), run: (to) => x.run({ op: "rename_branch", from: r.name, to: to.trim() }) }),
    });
    if (!holder) list.push({ label: t("deleteBranch"), danger: true, run: () => confirm(x, t("deleteBranch"), t("deleteBranchText", values), t("deleteBranch"), { op: "delete_branch", name: r.name }) });
  } else list.push({ label: t("deleteRemoteBranch"), danger: true, run: () => confirm(x, t("deleteRemoteBranch"), t("deleteRemoteBranchText", values), t("deleteRemoteBranch"), { op: "delete_remote_branch", name: r.name }) });
  return list;
}

export function commitActions(x: Context, c: Commit): Action[] {
  const list: Action[] = [];
  const own = ownCommits(x);
  const branch = branchOf(x) ?? "HEAD";
  const copy: Action = {
    label: t("copy"),
    apart: true,
    items: [
      { label: `${t("copySha")} (${short(c.hash)}…)`, run: () => x.copy(c.hash) },
      { label: t("copyShort"), run: () => x.copy(short(c.hash)) },
      { label: t("copyMessage"), run: () => api.commitDetail(x.project.path, c.hash).then((d) => x.copy(d.message), x.onerror) },
    ],
  };
  const url = link(x, c.hash);
  if (url) copy.items!.push({ label: t("copyLink"), run: () => x.copy(url) });

  if (isStash(c)) return [...refActions(x, c.refs.find((r) => r.kind === "stash")!, c), copy];
  // The gestures of each name fit in a list of their own; the most common one comes first.
  for (const r of c.refs) {
    const first = refActions(x, r, c).find((a) => a.main);
    // A branch and its remote one lead to the same place.
    if (first && !list.some((a) => a.label === first.label)) list.push(first);
  }
  const head = x.repo.worktrees.find((w) => w.path === x.worktree)?.head;
  if (c.hash !== head) list.push({ label: t("checkoutCommit"), run: () => x.checkout(c.hash) });
  for (const r of c.refs) list.push({ label: r.name, items: refActions(x, r, c) });
  list.push(copy);
  list.push({
    label: t("newBranchHere"),
    apart: true,
    run: () => x.prompt({ title: t("newBranchHere"), label: t("branch"), ok: t("create"), run: (name) => x.run({ op: "branch", name: name.trim(), at: c.hash }) }),
  });
  list.push({
    label: t("newTagHere"),
    run: () =>
      x.prompt({ title: t("newTagHere"), label: t("tagName"), extra: t("tagMessage"), ok: t("create"), run: (name, message) => x.run({ op: "tag", name: name.trim(), at: c.hash, message }) }),
  });
  list.push({ label: t("newWorktreeHere"), main: true, run: () => x.newWorktree(c.hash) });
  if (own.has(c.hash)) {
    list.push({ label: t("revert"), apart: true, run: () => x.run({ op: "revert", commits: [c.hash] }) });
    list.push({
      label: t("reword"),
      run: () =>
        rewrite(x, c.hash, () =>
          api.commitDetail(x.project.path, c.hash).then(
            (d) => x.prompt({ title: t("reword"), label: t("message"), value: d.message, long: true, ok: t("save"), run: (message) => x.run({ op: "squash", commits: [c.hash], message }) }),
            x.onerror,
          ),
        ),
    });
    list.push({ label: t("drop"), danger: true, run: () => drop(x, [c]) });
  } else list.push({ label: t("cherryPick", { branch }), apart: true, run: () => x.run({ op: "cherry_pick", commits: [c.hash] }) });
  if (c.hash !== head)
    list.push({
      label: t("resetTo", { branch }),
      danger: true,
      run: () => {
        const to = (mode: "soft" | "mixed" | "hard") => () => void x.run({ op: "reset", to: c.hash, mode });
        x.ask({
          title: t("resetTo", { branch }),
          text: t("resetText"),
          answers: [
            { label: t("resetHard"), kind: "danger-button", run: to("hard") },
            { label: t("resetSoft"), run: to("soft") },
            { label: t("resetMixed"), kind: "primary", run: to("mixed") },
          ],
        });
      },
    });
  return list;
}

function drop(x: Context, commits: Commit[]) {
  rewrite(x, commits.at(-1)!.hash, () =>
    confirm(x, t("drop"), t("dropText", { list: commits.map((c) => `« ${c.subject} »`).join(", ") }), t("drop"), { op: "drop", commits: commits.map((c) => c.hash) }),
  );
}

/** `commits` from the newest to the oldest, as in the graph. */
export function groupActions(x: Context, commits: Commit[]): Action[] {
  const hashes = commits.map((c) => c.hash);
  const count = String(commits.length);
  const own = ownCommits(x);
  const list: Action[] = [
    { label: t("copyShas", { count }), run: () => x.copy(hashes.join("\n")) },
    { label: t("copyList"), run: () => x.copy(commits.map((c) => `${short(c.hash)} ${c.subject}`).join("\n")) },
  ];
  if (commits.length === 2) list.push({ label: t("compare"), apart: true, run: () => x.compare(commits[1], commits[0]) });
  if (commits.some(isStash)) return list;
  if (!hashes.some((h) => own.has(h)))
    list.push({ label: t("cherryPickMany", { count, branch: branchOf(x) ?? "HEAD" }), apart: true, run: () => x.run({ op: "cherry_pick", commits: hashes }) });
  if (hashes.every((h) => own.has(h))) {
    list.push({ label: t("revertMany", { count }), apart: true, run: () => x.run({ op: "revert", commits: hashes }) });
    if (commits.every((c, i) => i === commits.length - 1 || (c.parents.length === 1 && c.parents[0] === hashes[i + 1])))
      list.push({
        label: t("squash", { count }),
        run: () =>
          rewrite(x, hashes.at(-1)!, () =>
            Promise.all(hashes.map((h) => api.commitDetail(x.project.path, h))).then(
              (all) =>
                x.prompt({
                  title: t("squash", { count }),
                  label: t("message"),
                  value: all.map((d) => d.message).reverse().join("\n\n"),
                  long: true,
                  ok: t("squashOk"),
                  run: (message) => x.run({ op: "squash", commits: hashes, message }),
                }),
              x.onerror,
            ),
          ),
      });
    list.push({ label: t("dropMany", { count }), danger: true, run: () => drop(x, commits) });
  }
  return list;
}

/** On the changes that are not committed yet. */
export function pendingActions(x: Context, show: () => void): Action[] {
  const list: Action[] = [{ label: t("showChanges"), run: show }];
  // Both would break what is in progress.
  if (x.repo.progress) return list;
  return [
    ...list,
    {
      label: t("stash"),
      run: () => x.prompt({ title: t("stash"), label: t("stashName"), text: t("stashText"), optional: true, ok: t("stash"), run: (message) => x.run({ op: "stash", message }) }),
    },
    {
      label: t("discard"),
      danger: true,
      apart: true,
      run: () => confirm(x, t("discard"), t("discardText", { count: String(x.repo.status?.changes.length ?? 0) }), t("discard"), { op: "discard" }),
    },
  ];
}
