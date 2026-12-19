import { pairing } from "../link";
import { CONNECT, invited } from "./code";
import { connectionStore, draftStore } from "./store";

export const connection = connectionStore(pairing);

export const draft = draftStore();

export function opened(path: string): string {
  const code = invited(path);
  if (code === null) {
    return path;
  }
  draft.write(code);
  return CONNECT;
}
