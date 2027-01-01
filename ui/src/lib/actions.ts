export interface Action {
  label: string;
  run?: () => unknown;
  /** Opens a second list instead of running something. */
  items?: Action[];
  /** A line separates it from the previous ones. */
  apart?: boolean;
  danger?: boolean;
  /** Also shown as a button next to the detail of a commit. */
  main?: boolean;
}
export interface Question {
  title: string;
  text: string;
  answers: { label: string; run: () => void; kind?: "primary" | "danger-button" }[];
}
/** Asks for a name or a message. */
export interface Prompt {
  title: string;
  label: string;
  text?: string;
  value?: string;
  /** Several lines. */
  long?: boolean;
  /** A second, optional text. */
  extra?: string;
  optional?: boolean;
  ok: string;
  run: (value: string, extra: string) => Promise<boolean>;
}
export interface MenuAt {
  x: number;
  y: number;
  /** The list goes up from that point. */
  above?: boolean;
  items: Action[];
}
