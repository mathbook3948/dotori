import { tokens } from "../theme.gen";

const LEAVE_MS = Number.parseInt(tokens.motion.sheet.duration, 10);

const leaving = new Set<string>();
const raised = new Map<string, Raised>();

export type Raised = {
  readonly lasts?: number;
  readonly lower: () => void;
  readonly dragged: (moved: number) => void;
  readonly dropped: (
    moved: number,
    velocity: number,
    canceled: boolean,
  ) => void;
};

export const sheet = {
  raised(id: string, how: Raised) {
    raised.set(id, how);
  },
  dragged(id: string, moved: number) {
    if (!leaving.has(id)) {
      raised.get(id)?.dragged(moved);
    }
  },
  dropped(id: string, moved: number, velocity: number, canceled: boolean) {
    if (!leaving.has(id)) {
      raised.get(id)?.dropped(moved, velocity, canceled);
    }
  },
  leaving(id: string) {
    return leaving.has(id);
  },
  leave(id: string, onClose: () => void) {
    if (leaving.has(id)) {
      return;
    }
    leaving.add(id);
    const how = raised.get(id);
    how?.lower();
    setTimeout(() => {
      onClose();
      leaving.delete(id);
      raised.delete(id);
    }, how?.lasts ?? LEAVE_MS);
  },
};
