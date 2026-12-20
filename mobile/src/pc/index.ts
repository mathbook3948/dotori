import { done } from "../feel";
import { pairing } from "../link";
import { CONNECT, HOME, invited, screenFor } from "./code";
import { connectionStore, draftStore, scanGate, stepStore } from "./store";

export const connection = connectionStore(pairing);

export const draft = draftStore();

export const scanning = scanGate();

export const welcoming = stepStore(connection);

export async function opened(path: string): Promise<string> {
  const code = invited(path);
  if (code === null) {
    return path;
  }
  draft.write(code);
  welcoming.go("joining");
  const { phase } = connection.snapshot();
  if (phase !== "starting") {
    return screenFor(phase);
  }
  try {
    return (await pairing.kept()) === null ? HOME : CONNECT;
  } catch {
    return CONNECT;
  }
}

export async function joined(code: string): Promise<boolean> {
  if (!(await connection.join(code))) {
    return false;
  }
  done();
  draft.write("");
  welcoming.forget();
  return true;
}
