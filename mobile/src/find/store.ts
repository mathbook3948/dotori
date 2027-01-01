import type { Hit, Link, LinkEvent, PastLine } from "../link/link";
import { store, type Store } from "../store";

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
  readonly query: string;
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

export type FindStore = Store<Finding> & {
  readonly search: (query: string) => void;
  readonly more: () => void;
  readonly again: () => void;
  readonly open: (hit: Hit, onArrived?: () => void) => void;
  readonly leave: () => void;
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

export function stretchOf({ opened }: Finding): Opened | null {
  return opened !== null && opened.arrived && opened.failed === null
    ? opened
    : null;
}

export function soughtLine(opened: Opened): string {
  return `${opened.id}:${String(opened.nth)}`;
}

export function findStore(link: Link): FindStore {
  let askedMore: string | null = null;
  let askedOlder: string | null = null;
  let askedNewer: string | null = null;
  let landed: (() => void) | null = null;

  const finding = store<Finding>({ looked: BLANK, opened: null }, () => {
    const unhear = link.open(hear);
    ask();
    return () => {
      unhear();
      askedMore = null;
      askedOlder = null;
      askedNewer = null;
    };
  });

  function change(to: Partial<Finding>) {
    finding.change({ ...finding.snapshot(), ...to });
  }

  function ask() {
    const { looked, opened } = finding.snapshot();
    if (!looked.answered) {
      link.find(looked.query.trim(), null);
    }
    if (opened !== null && !opened.arrived) {
      link.past(opened.id, "around");
    }
  }

  function hear(event: LinkEvent) {
    const { looked, opened } = finding.snapshot();
    if (event.kind === "found" && event.query === looked.query.trim()) {
      if (event.before === null) {
        askedMore = null;
        change({ looked: { ...looked, ...event.found, answered: true } });
      } else if (event.before === looked.next) {
        askedMore = null;
        change({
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
        askedOlder = null;
        askedNewer = null;
        change({ opened: { ...opened, ...run, arrived: true } });
        const land = landed;
        landed = null;
        if (run.failed === null) {
          land?.();
        }
      } else if (event.toward === "before" && event.id === opened.older) {
        askedOlder = null;
        change({
          opened: {
            ...opened,
            lines: [...run.lines, ...opened.lines],
            older: run.older,
          },
        });
      } else if (event.toward === "after" && event.id === opened.newer) {
        askedNewer = null;
        change({
          opened: {
            ...opened,
            lines: [...opened.lines, ...run.lines],
            newer: run.newer,
          },
        });
      }
    } else if (event.kind === "again") {
      askedMore = null;
      askedOlder = null;
      askedNewer = null;
      ask();
    }
  }

  return {
    subscribe: finding.subscribe,
    snapshot: finding.snapshot,
    search(query) {
      const { looked, opened } = finding.snapshot();
      if (opened !== null && opened.failed !== null) {
        change({ opened: null });
      }
      if (query.trim() === looked.query.trim()) {
        change({ looked: { ...looked, query } });
        return;
      }
      askedMore = null;
      if (query.trim() === "") {
        change({ looked: { ...BLANK, query } });
        link.find("", null);
        return;
      }
      change({ looked: { ...looked, query, answered: false } });
      if (finding.watched()) {
        link.find(query.trim(), null);
      }
    },
    more() {
      const { looked } = finding.snapshot();
      const from = looked.next;
      if (
        from !== null &&
        askedMore !== from &&
        link.find(looked.query.trim(), from)
      ) {
        askedMore = from;
      }
    },
    again() {
      const query = finding.snapshot().looked.query.trim();
      if (query !== "" && finding.watched()) {
        link.find(query, null);
      }
    },
    open(hit, onArrived) {
      landed = onArrived ?? null;
      askedOlder = null;
      askedNewer = null;
      change({
        opened: {
          id: hit.record,
          nth: hit.nth,
          query: finding.snapshot().looked.query,
          lines: [],
          older: null,
          newer: null,
          failed: null,
          arrived: false,
        },
      });
      if (finding.watched()) {
        link.past(hit.record, "around");
      }
    },
    leave() {
      landed = null;
      if (finding.snapshot().opened !== null) {
        change({ opened: null });
      }
    },
    older() {
      const from = finding.snapshot().opened?.older ?? null;
      if (from !== null && askedOlder !== from && link.past(from, "before")) {
        askedOlder = from;
      }
    },
    newer() {
      const from = finding.snapshot().opened?.newer ?? null;
      if (from !== null && askedNewer !== from && link.past(from, "after")) {
        askedNewer = from;
      }
    },
  };
}
