import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import type { AgentState, Conversation } from "./api";
import type { Key } from "./i18n.svelte";

/** A conversation, as shown in the list, the tabs and its terminal. */
export class Chat {
  entry: Conversation;
  title = $state("");
  agent = $state("");
  name = $state("");
  now = $state<AgentState>({ state: "starting" });
  notice = $state("");
  /** A level or a name; empty for the agent's own default. */
  model = $state("");
  /** Asked for during a turn, applied after it. */
  modelNext = $state(false);
  /** The other computer that runs it now. */
  remote = $state<string | null>(null);
  takingOver = $state(false);

  constructor(entry: Conversation, name: string) {
    this.entry = entry;
    this.title = entry.title;
    this.agent = entry.agent;
    this.name = name;
    // One from another computer waits to be asked: both would resume it otherwise.
    if (entry.ended || entry.elsewhere) this.now = { state: "exited" };
  }
}

const list = $state<Chat[]>([]);

export const chats = {
  add: (chat: Chat) => void list.push(chat),
  remove(drop: (c: Chat) => boolean) {
    for (let i = list.length - 1; i >= 0; i--) if (drop(list[i])) list.splice(i, 1);
  },
  of: (project: string) => list.filter((c) => c.entry.project === project),
  working: (project?: string) =>
    list.some((c) => c.now.state === "working" && (!project || c.entry.project === project)),
};

/** Its agent runs on this computer. */
export const isLive = (c: Chat) => c.now.state !== "exited" && !c.remote;

export const stateKey = (s: AgentState) => `state${s.state[0].toUpperCase()}${s.state.slice(1)}` as Key;

export async function notify(title: string, body: string) {
  // The change is already on screen.
  if (document.hasFocus()) return;
  if ((await isPermissionGranted()) || (await requestPermission()) === "granted") sendNotification({ title, body });
}
