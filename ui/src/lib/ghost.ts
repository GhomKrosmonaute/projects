import { EditorSelection, StateEffect, StateField, Text, type EditorState } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";

/** How much of the suggestion is accepted: next word, first line, everything. */
type Scope = 0 | 1 | 2;
interface Ghost {
  pos: number;
  text: string;
  scope: Scope;
}

export const setGhost = StateEffect.define<Ghost | null>();
export const suggest = (pos: number, text: string) => setGhost.of(text ? { pos, text, scope: 1 } : null);

const WORD = /^\s*(?:[\p{L}\p{N}_]+|[^\p{L}\p{N}_\s]+)/u;
const LINE = /^\s*[^\n]*/;
export const kept = ({ text, scope }: Ghost) =>
  scope === 2 ? text : ((scope ? LINE : WORD).exec(text)?.[0] ?? text);

class GhostWidget extends WidgetType {
  constructor(readonly ghost: Ghost) {
    super();
  }
  eq(other: GhostWidget) {
    return other.ghost.text === this.ghost.text && other.ghost.scope === this.ghost.scope;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("span");
    box.className = "cm-ghost";
    const first = document.createElement("mark");
    first.textContent = kept(this.ghost);
    box.append(first, this.ghost.text.slice(first.textContent.length));
    let last = 0;
    box.addEventListener(
      "wheel",
      (e) => {
        e.preventDefault();
        // A touchpad sends dozens of events for one gesture.
        if (!e.deltaY || e.timeStamp - last < 150) return;
        last = e.timeStamp;
        rescope(e.deltaY > 0 ? 1 : -1)(view);
      },
      { passive: false },
    );
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

const field = StateField.define<Ghost | null>({
  create: () => null,
  update(ghost, tr) {
    for (const e of tr.effects) if (e.is(setGhost)) return e.value;
    if (!ghost || (!tr.docChanged && !tr.selection)) return ghost;
    const { main } = tr.state.selection;
    if (tr.docChanged) {
      // Typing what is suggested moves along it.
      const typed = tr.isUserEvent("input.type") ? tr.state.sliceDoc(ghost.pos, main.head) : "";
      const same = typed && tr.changes.newLength - tr.changes.length === typed.length;
      if (!same || !ghost.text.startsWith(typed) || typed === ghost.text) return null;
      return { ...ghost, pos: main.head, text: ghost.text.slice(typed.length) };
    }
    return main.empty && main.head === ghost.pos ? ghost : null;
  },
  provide: (f) =>
    EditorView.decorations.from(f, (ghost) =>
      ghost ? Decoration.set(Decoration.widget({ widget: new GhostWidget(ghost), side: 1 }).range(ghost.pos)) : Decoration.none,
    ),
});

export const ghostOf = (state: EditorState) => state.field(field, false) ?? null;

const rescope = (by: 1 | -1) => (view: EditorView) => {
  const ghost = ghostOf(view.state);
  if (!ghost) return false;
  const scope = Math.min(2, Math.max(0, ghost.scope + by)) as Scope;
  view.dispatch({ effects: setGhost.of({ ...ghost, scope }) });
  return true;
};

function accept(view: EditorView) {
  const ghost = ghostOf(view.state);
  if (!ghost) return false;
  const text = kept(ghost);
  const rest = ghost.text.slice(text.length);
  const pos = ghost.pos + text.length;
  view.dispatch({
    // Split here: a file with mixed line endings would keep "\n" inside a line.
    changes: { from: ghost.pos, insert: Text.of(text.split("\n")) },
    selection: EditorSelection.cursor(pos),
    effects: setGhost.of(rest.trim() ? { ...ghost, pos, text: rest } : null),
    userEvent: "input.complete",
    scrollIntoView: true,
  });
  return true;
}

function reject(view: EditorView) {
  if (!ghostOf(view.state)) return false;
  view.dispatch({ effects: setGhost.of(null) });
  return true;
}

export const ghostText = field;
export const ghostKeys = [
  { key: "Tab", run: accept },
  { key: "Escape", run: reject },
  { key: "Ctrl-ArrowDown", run: rescope(1) },
  { key: "Ctrl-ArrowUp", run: rescope(-1) },
];
