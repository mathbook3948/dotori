import { tokens } from "../theme.gen";

const LEAVE_MS = Number.parseInt(tokens.motion.greet.duration, 10);

const leaving = new Set<string>();
const listeners = new Set<() => void>();

function changed() {
  for (const listener of listeners) {
    listener();
  }
}

export const sheet = {
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
  leaving(id: string) {
    return leaving.has(id);
  },
  leave(id: string, onClose: () => void) {
    if (leaving.has(id)) {
      return;
    }
    leaving.add(id);
    changed();
    setTimeout(() => {
      onClose();
      leaving.delete(id);
      changed();
    }, LEAVE_MS);
  },
};
