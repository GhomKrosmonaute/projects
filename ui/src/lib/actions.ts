export interface Action {
  label: string;
  run: () => void;
}
export interface Question {
  title: string;
  text: string;
  answers: (Action & { kind?: "primary" | "danger-button" })[];
}
