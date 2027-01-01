import type { Theme } from "./theme.svelte";
import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export interface Project {
  path: string;
  name: string;
  remote: string | null;
  branch: string | null;
}
/** A project of another computer, through the shared folder. */
export interface SharedProject {
  remote: string;
  name: string;
  url: string;
  tab: number | null;
}
export interface Home {
  opened: Project[];
  workspace: Project[];
  workspaces: string[];
  absent: SharedProject[];
}
export interface Tabs {
  projects: Project[];
  absent: SharedProject[];
}
export interface Repo {
  full_name: string;
  private: boolean;
  description: string | null;
  remote: string | null;
}
export type Account = { state: "logged_out" } | { state: "connected"; repos: Repo[]; own: boolean };
export interface Worktree {
  path: string;
  branch: string | null;
  head: string;
  missing: boolean;
}
export interface Ref {
  name: string;
  kind: "branch" | "remote" | "tag" | "stash";
}
export interface Commit {
  /** Empty for the changes that are not committed yet. */
  hash: string;
  parents: string[];
  author: string;
  time: number;
  subject: string;
  refs: Ref[];
  lane: number;
  up: number[];
  down: number[];
  through: number[];
}
export interface Change {
  path: string;
  old_path: string | null;
  kind: "added" | "modified" | "deleted" | "renamed" | "conflict" | "untracked";
}
export interface Status {
  upstream: string | null;
  ahead: number;
  behind: number;
  changes: Change[];
}
export interface RepoState {
  worktrees: Worktree[];
  commits: Commit[];
  status: Status | null;
  progress: Progress | null;
}
/** What git started in the worktree and waits to finish. */
export type Progress = "merge" | "rebase" | "cherry-pick" | "revert";
/** Commits go from the newest to the oldest. */
export type HistoryOp =
  | { op: "branch"; name: string; at: string }
  | { op: "rename_branch"; from: string; to: string }
  | { op: "delete_branch" | "delete_remote_branch" | "push_tag" | "delete_tag"; name: string }
  | { op: "tag"; name: string; at: string; message: string }
  | { op: "cherry_pick" | "revert" | "drop"; commits: string[] }
  | { op: "squash"; commits: string[]; message: string }
  | { op: "reset"; to: string; mode: "soft" | "mixed" | "hard" }
  | { op: "merge"; target: string }
  | { op: "rebase"; onto: string }
  | { op: "stash"; message: string }
  | { op: "stash_apply" | "stash_pop" | "stash_drop"; hash: string }
  | { op: "resolve"; path: string; with: "current" | "incoming" | "edited" }
  | { op: "discard" | "force_push" | "continue" | "skip" | "abort" };
export interface Removal {
  changes: number;
  unpushed: number;
  ignored: string[];
}
export interface CommitDetail {
  hash: string;
  author: string;
  email: string;
  time: number;
  message: string;
  patch: string;
}
export interface Choice {
  agent: string;
  model?: string | null;
}
export interface Orders {
  conversation: Choice[];
  completion: Choice[];
}
export interface Settings {
  workspaces: string[];
  shared?: string | null;
  language?: string | null;
  mouse_off?: string[];
  agents: Orders;
  projects?: Record<string, Orders>;
}
export interface LaunchOption extends Choice {
  name: string;
}
export interface Conversation {
  id: string;
  project: string;
  worktree: string;
  title: string;
  agent: string;
  ended: boolean;
  /** The other computer it was last used on. */
  elsewhere: string | null;
}
export interface Message {
  role: "user" | "assistant";
  agent: string;
  text: string;
}
export interface Remote {
  running_on: string | null;
  messages: Message[];
}
export type AgentState =
  | { state: "starting" | "working" | "idle" | "trust" | "exited" }
  | { state: "waiting"; until: string };
export type AgentEvent =
  | ({ type: "state" } & AgentState)
  | { type: "switch"; agent: string; name: string; reason: "first" | "relay" | "return" }
  | { type: "skipped"; agent: string; why: string }
  | { type: "model"; model: string | null }
  | { type: "title"; title: string }
  | { type: "error"; message: string }
  | { type: "moved"; machine: string };
export interface AgentInfo {
  id: string;
  name: string;
  color: string | null;
  installed: boolean;
  builtin: boolean;
  custom: boolean;
  completes: boolean;
  mouse: boolean;
  low: string | null;
  medium: string | null;
  high: string | null;
}
export interface Model {
  id: string;
  name: string;
}
export interface AgentList {
  agents: AgentInfo[];
  errors: [string, string][];
}
/** The parts of a definition that the form edits; the others go through unchanged. */
export interface AgentDef {
  id: string;
  name: string;
  launch: {
    command: string[];
    skip_permissions_args: string[];
    model_args: string[];
    prompt_args: string[];
    session_args: string[];
  };
  resume: { args: string[] } | null;
  quota: { command: string[] } | null;
  models: {
    low?: string | null;
    medium?: string | null;
    high?: string | null;
    others: string[];
    list_command: string[];
    list_pattern: string | null;
    switch: string[];
  };
  headless: { command: string[]; timeout_secs: number } | null;
}
export interface Check {
  what: "command" | "resume" | "history" | "models" | "quota" | "completion";
  ok: boolean | null;
  detail: string;
}

export interface FileEntry {
  name: string;
  dir: boolean;
  ignored: boolean;
}
export type FileContent =
  | { state: "same" }
  | { state: "missing" }
  | { state: "unsupported" }
  | { state: "file"; text: string; version: string; private: boolean };
export interface Found {
  files: string[];
  hits: { path: string; line: number; text: string }[];
}

export interface Version {
  current: string;
  /** False for a build started from the sources. */
  packaged: boolean;
  available: string | null;
}

export const api = {
  home: () => invoke<Home>("home"),
  github: () => invoke<Account>("github"),
  githubLogin: () => invoke<string>("github_login"),
  githubWait: () => invoke<void>("github_wait"),
  githubOpen: () => invoke<void>("github_open"),
  githubCancel: () => invoke<void>("github_cancel"),
  githubLogout: () => invoke<void>("github_logout"),
  tabs: () => invoke<Tabs>("tabs"),
  openProject: (path: string) => invoke<Project>("open_project", { path }),
  closeTab: (path: string) => invoke<void>("close_tab", { path }),
  forget: (path: string) => invoke<void>("forget", { path }),
  clone: (fullName: string, workspace: string) => invoke<Project>("clone_repo", { fullName, workspace }),
  cloneShared: (remote: string, workspace: string) => invoke<Project>("clone_shared", { remote, workspace }),
  closeSharedTab: (remote: string) => invoke<void>("close_shared_tab", { remote }),
  driveFolders: () => invoke<string[]>("drive_folders"),
  /** Null stops sharing. */
  setShared: (dir: string | null) => invoke<Settings>("set_shared", { dir }),
  settings: () => invoke<Settings>("settings"),
  setWorkspaces: (workspaces: string[]) => invoke<void>("set_workspaces", { workspaces }),
  repo: (path: string, worktree: string, limit: number) => invoke<RepoState>("repo", { path, worktree, limit }),
  addWorktree: (path: string, dest: string, branch: string, base: string) =>
    invoke<void>("add_worktree", { path, dest, branch, base }),
  removal: (worktree: string) => invoke<Removal>("removal", { worktree }),
  removeWorktree: (path: string, worktree: string, force: boolean) =>
    invoke<void>("remove_worktree", { path, worktree, force }),
  commit: (worktree: string, message: string, paths: string[]) => invoke<void>("commit", { worktree, message, paths }),
  checkout: (worktree: string, target: string) => invoke<void>("checkout", { worktree, target }),
  fetch: (worktree: string) => invoke<void>("fetch", { worktree }),
  pull: (worktree: string) => invoke<void>("pull", { worktree }),
  push: (worktree: string) => invoke<void>("push", { worktree }),
  diff: (worktree: string, file: string) => invoke<string>("diff", { worktree, file }),
  theme: () => invoke<Theme>("theme"),
  saveTheme: (theme: Theme) => invoke<void>("save_theme", { theme }),
  addWallpaper: (source: string) => invoke<string>("add_wallpaper", { source }),
  wallpaper: (file: string) => invoke<ArrayBuffer>("wallpaper", { file }),
  fonts: () => invoke<{ name: string; mono: boolean }[]>("fonts"),
  pickImage: () => open({ filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }] }),
  history: (worktree: string, op: HistoryOp) => invoke<void>("history", { worktree, op }),
  published: (path: string, hash: string) => invoke<boolean>("published", { path, hash }),
  compare: (path: string, from: string, to: string) => invoke<string>("compare", { path, from, to }),
  commitDetail: (path: string, hash: string) => invoke<CommitDetail>("commit_detail", { path, hash }),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  launchOptions: (project: string) => invoke<LaunchOption[]>("launch_options", { project }),
  /** What owns the conversations outside of any project, and the folder they start in. */
  computer: () => invoke<{ project: string; folder: string }>("computer"),
  conversations: (project: string) => invoke<Conversation[]>("conversations", { project }),
  createConversation: (project: string, worktree: string, choice: Choice) =>
    invoke<Conversation>("create_conversation", { project, worktree, choice }),
  /** Raw terminal output and events arrive in order on one channel. Not started when another computer runs it: its name comes back. */
  runConversation: (id: string, rows: number, cols: number, receive: (m: ArrayBuffer | AgentEvent) => void) =>
    invoke<string | null>("run_conversation", { id, rows, cols, channel: new Channel(receive) }),
  sharedConversation: (id: string) => invoke<Remote | null>("shared_conversation", { id }),
  takeOver: (id: string) => invoke<void>("take_over", { id }),
  writeAgent: (id: string, data: string) => invoke<void>("write_agent", { id, data }),
  resizeAgent: (id: string, rows: number, cols: number) => invoke<void>("resize_agent", { id, rows, cols }),
  setModel: (id: string, model: string | null) => invoke<void>("set_model", { id, model }),
  stopAgent: (id: string) => invoke<void>("stop_agent", { id }),
  agentModels: (id: string) => invoke<Model[]>("agent_models", { id }),
  commitMessage: (project: string, worktree: string, paths: string[], agent?: string) =>
    invoke<{ name: string; text: string }>("commit_message", { project, worktree, paths, agent }),
  closeConversation: (id: string) => invoke<void>("close_conversation", { id }),
  trusted: (project: string) => invoke<boolean>("trusted", { project }),
  trust: (project: string) => invoke<void>("trust_project", { project }),
  agents: () => invoke<AgentList>("agents"),
  agentSource: (id: string) => invoke<string>("agent_source", { id }),
  parseAgent: (source: string) => invoke<AgentDef>("parse_agent", { source }),
  renderAgent: (def: AgentDef) => invoke<string>("render_agent", { def }),
  saveAgent: (source: string) => invoke<AgentDef>("save_agent", { source }),
  deleteAgent: (id: string) => invoke<void>("delete_agent", { id }),
  testAgent: (source: string) => invoke<Check[]>("test_agent", { source }),
  listDirs: (worktree: string, dirs: string[]) => invoke<FileEntry[][]>("list_dirs", { worktree, dirs }),
  readFile: (worktree: string, file: string, known: string | null) =>
    invoke<FileContent>("read_file", { worktree, file, known }),
  /** Null when the file on disk is not the known version: nothing was written. */
  writeFile: (worktree: string, file: string, text: string, known: string | null) =>
    invoke<string | null>("write_file", { worktree, file, text, known }),
  searchFiles: (worktree: string, query: string) => invoke<Found>("search_files", { worktree, query }),
  complete: (project: string, worktree: string, file: string, before: string, after: string) =>
    invoke<{ name: string; text: string }>("complete", { project, worktree, file, before, after }),
  checkUpdate: () => invoke<Version>("check_update"),
  installUpdate: (progress: (percent: number) => void) => invoke<void>("install_update", { progress: new Channel(progress) }),
  openReleases: () => invoke<void>("open_releases"),
  cancelCompletion: () => invoke<void>("cancel_completion"),
  pickDirectory: () => open({ directory: true }),
};
