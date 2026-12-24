import type { Hit, Link, PastLine } from "../link/link";

export type Looked = {
  readonly query: string;
  readonly hits: readonly Hit[];
  readonly next: string | null;
  readonly none: string;
  readonly failed: string | null;
  readonly answered: boolean;
};

export type Opened = {
  readonly id: string;
  readonly nth: number;
  readonly lines: readonly PastLine[];
  readonly older: string | null;
  readonly newer: string | null;
  readonly failed: string | null;
  readonly arrived: boolean;
};

export type Finding = {
  readonly looked: Looked;
  readonly opened: Opened | null;
};

export type FindStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Finding;
  readonly search: (query: string) => void;
  readonly more: () => void;
  readonly open: (hit: Hit) => void;
  readonly older: () => void;
  readonly newer: () => void;
};

const BLANK: Looked = {
  query: "",
  hits: [],
  next: null,
  none: "",
  failed: null,
  answered: true,
};

export function arrivedFind(looked: Looked): Looked | null {
  return looked.answered || looked.hits.length > 0 ? looked : null;
}

export function arrivedPast(opened: Opened | null): Opened | null {
  return opened !== null && opened.arrived ? opened : null;
}

export function soughtLine(opened: Opened): string {
  return `${opened.id}:${String(opened.nth)}`;
}

export function findStore(link: Link): FindStore {
  const listeners = new Set<() => void>();
  let finding: Finding = { looked: BLANK, opened: null };
  let asked: string | null = null;
  let unhear: (() => void) | null = null;

  function change(next: Finding) {
    finding = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function ask() {
    const { looked, opened } = finding;
    if (!looked.answered) {
      link.find(looked.query.trim(), null);
    }
    if (opened !== null && !opened.arrived) {
      link.past(opened.id, "around");
    }
  }

  function further(from: string | null, send: (from: string) => boolean) {
    if (from !== null && asked !== from && send(from)) {
      asked = from;
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          const { looked, opened } = finding;
          if (event.kind === "found" && event.query === looked.query.trim()) {
            if (event.before === null) {
              change({
                opened,
                looked: { ...looked, ...event.found, answered: true },
              });
            } else if (event.before === looked.next) {
              change({
                opened,
                looked: {
                  ...looked,
                  ...event.found,
                  hits: [...looked.hits, ...event.found.hits],
                },
              });
            }
          } else if (event.kind === "past" && opened !== null) {
            const { run } = event;
            if (event.toward === "around" && event.id === opened.id) {
              change({ looked, opened: { ...opened, ...run, arrived: true } });
            } else if (event.toward === "before" && event.id === opened.older) {
              change({
                looked,
                opened: {
                  ...opened,
                  lines: [...run.lines, ...opened.lines],
                  older: run.older,
                },
              });
            } else if (event.toward === "after" && event.id === opened.newer) {
              change({
                looked,
                opened: {
                  ...opened,
                  lines: [...opened.lines, ...run.lines],
                  newer: run.newer,
                },
              });
            }
          } else if (event.kind === "again") {
            asked = null;
            ask();
          }
        });
        ask();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => finding,
    search(query) {
      const { looked, opened } = finding;
      if (query.trim() === looked.query.trim()) {
        change({ opened, looked: { ...looked, query } });
        return;
      }
      asked = null;
      if (query.trim() === "") {
        change({ opened, looked: { ...BLANK, query } });
        link.find("", null);
        return;
      }
      change({ opened, looked: { ...looked, query, answered: false } });
      if (unhear !== null) {
        link.find(query.trim(), null);
      }
    },
    more() {
      const { looked } = finding;
      further(looked.next, (from) => link.find(looked.query.trim(), from));
    },
    open(hit) {
      asked = null;
      change({
        looked: finding.looked,
        opened: {
          id: hit.record,
          nth: hit.nth,
          lines: [],
          older: null,
          newer: null,
          failed: null,
          arrived: false,
        },
      });
      if (unhear !== null) {
        link.past(hit.record, "around");
      }
    },
    older() {
      further(finding.opened?.older ?? null, (from) =>
        link.past(from, "before"),
      );
    },
    newer() {
      further(finding.opened?.newer ?? null, (from) =>
        link.past(from, "after"),
      );
    },
  };
}
