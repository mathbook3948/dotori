import { tokens } from "../theme.gen";

const LEAVE_MS = Number.parseInt(tokens.motion.greet.duration, 10);

let leaving = false;
let timer: ReturnType<typeof setTimeout> | null = null;
const listeners = new Set<() => void>();

function change(next: boolean) {
  leaving = next;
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
  leaving() {
    return leaving;
  },
  leave(onClose: () => void) {
    if (timer !== null) {
      return;
    }
    change(true);
    timer = setTimeout(() => {
      timer = null;
      onClose();
      change(false);
    }, LEAVE_MS);
  },
};
