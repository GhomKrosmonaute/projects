import { api, type AgentInfo, type Model } from "./api";
import { t, type Key } from "./i18n.svelte";

export const LEVELS = ["low", "medium", "high"] as const;
const isLevel = (s: string): s is (typeof LEVELS)[number] => (LEVELS as readonly string[]).includes(s);

/** A level in the user's language, an exact name as it is. */
export const modelName = (choice: string) => (isLevel(choice) ? t(`level_${choice}` as Key) : choice);

let agents = $state.raw<AgentInfo[]>([]);
let lists = $state.raw<Record<string, Model[]>>({});
const asked = new Set<string>();

export const models = {
  learn(known: AgentInfo[]) {
    agents = known;
    // A definition may have changed.
    asked.clear();
  },
  info: (agent: string) => agents.find((a) => a.id === agent),
  of: (agent: string) => lists[agent] ?? [],
  /** Asks the agent once: it may have to start, or to use the network. */
  load(agent: string) {
    if (asked.has(agent)) return;
    asked.add(agent);
    // Without an answer, the levels and a typed name still work.
    api.agentModels(agent).then(
      (l) => (lists = { ...lists, [agent]: l }),
      () => {},
    );
  },
};
