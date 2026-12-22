import type { Link, UsageReport, UsageSpan } from "../link/link";

export type Counting = {
  readonly span: UsageSpan;
  readonly report: UsageReport | null;
};

export type UsageStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Counting;
  readonly choose: (span: UsageSpan) => void;
};

export function usageStore(
  link: Link,
  initialSpan: UsageSpan = "today",
): UsageStore {
  const listeners = new Set<() => void>();
  let counting: Counting = { span: initialSpan, report: null };
  let unhear: (() => void) | null = null;

  function change(next: Counting) {
    counting = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind === "usage" && event.usage.span === counting.span) {
            change({ ...counting, report: event.usage });
          } else if (event.kind === "again") {
            link.usage(counting.span);
          }
        });
        link.usage(counting.span);
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => counting,
    choose(span) {
      if (span === counting.span) {
        return;
      }
      change({ ...counting, span });
      link.usage(span);
    },
  };
}
