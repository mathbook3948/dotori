import type { Link, UsageReport, UsageSpan } from "../link/link";
import { store, type Store } from "../store";

export type Counting = {
  readonly span: UsageSpan;
  readonly report: UsageReport | null;
};

export type UsageStore = Store<Counting> & {
  readonly choose: (span: UsageSpan) => void;
};

export function usageStore(link: Link): UsageStore {
  const counting = store<Counting>({ span: "today", report: null }, () => {
    const unhear = link.open((event) => {
      const { span } = counting.snapshot();
      if (event.kind === "usage" && event.usage.span === span) {
        counting.change({ span, report: event.usage });
      } else if (event.kind === "again") {
        link.usage(span);
      }
    });
    link.usage(counting.snapshot().span);
    return unhear;
  });

  return {
    subscribe: counting.subscribe,
    snapshot: counting.snapshot,
    choose(span) {
      if (span === counting.snapshot().span) {
        return;
      }
      counting.change({ ...counting.snapshot(), span });
      link.usage(span);
    },
  };
}
