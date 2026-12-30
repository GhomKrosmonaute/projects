/** A file open in the editor. */
export class Doc {
  readonly id: string;
  dirty = $state(false);
  /** Line to show, set again at each request. */
  goto = $state.raw<{ line: number } | null>(null);
  /** Set by its editor. False when nothing was written. */
  save: () => Promise<boolean> = async () => false;

  constructor(
    readonly project: string,
    readonly worktree: string,
    readonly path: string,
  ) {
    this.id = `${worktree}\n${path}`;
  }
  get name() {
    return this.path.slice(this.path.lastIndexOf("/") + 1);
  }
}

const list = $state<Doc[]>([]);
const AUTO = "completion";
let auto = $state(localStorage.getItem(AUTO) !== "off");

export const docs = {
  open(doc: Doc, line?: number) {
    const known = list.find((d) => d.id === doc.id && d.project === doc.project) ?? doc;
    if (known === doc) list.push(doc);
    if (line) known.goto = { line };
    return known.id;
  },
  remove(drop: (d: Doc) => boolean) {
    for (let i = list.length - 1; i >= 0; i--) if (drop(list[i])) list.splice(i, 1);
  },
  of: (project: string) => list.filter((d) => d.project === project),
  dirty: (project?: string) => list.some((d) => d.dirty && (!project || d.project === project)),
  /** Completion at each new line, for every editor. */
  get auto() {
    return auto;
  },
  set auto(on: boolean) {
    auto = on;
    localStorage.setItem(AUTO, on ? "on" : "off");
  },
};
