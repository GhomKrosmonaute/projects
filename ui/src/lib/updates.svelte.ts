import { api, type Version } from "./api";

let version = $state.raw<Version | null>(null);
let checking = $state(false);
/** Percentage downloaded; 100 while it installs; null when nothing is going on. */
let progress = $state<number | null>(null);
let dismissed = $state("");

export const updates = {
  get version() {
    return version;
  },
  get checking() {
    return checking;
  },
  get progress() {
    return progress;
  },
  /** To announce at the top of the window. */
  get announced() {
    return version?.available && version.available !== dismissed ? version.available : null;
  },
  dismiss: () => void (dismissed = version?.available ?? ""),
  async check() {
    checking = true;
    try {
      version = await api.checkUpdate();
    } finally {
      checking = false;
    }
  },
  /** The application restarts when it succeeds. */
  async install() {
    if (progress !== null) return;
    progress = 0;
    try {
      await api.installUpdate((p) => (progress = p));
    } finally {
      progress = null;
    }
  },
};
