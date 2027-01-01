import { useSyncExternalStore, type RefObject } from "react";
import { quotedLine } from "../chat/quote";
import type { TalkHandle } from "../chat/Talks";
import type { Line, Quote } from "../link/link";
import { useWide } from "../room";
import { stretchOf } from "./store";
import { find } from ".";

function stretchNow() {
  return stretchOf(find.snapshot());
}

export function useStretch(
  feed: RefObject<TalkHandle | null>,
  lines: readonly Line[],
) {
  const read = useSyncExternalStore(find.subscribe, stretchNow);
  const stretch = useWide() ? read : null;
  return {
    stretch,
    toLatest() {
      if (stretch === null) {
        feed.current?.toLatest();
      } else {
        find.leave();
      }
    },
    toItem(item: string) {
      find.leave();
      feed.current?.toItem(item);
    },
    toQuoted(quote: Quote) {
      if (quotedLine(lines, quote) !== undefined) {
        find.leave();
      }
      feed.current?.toQuoted(quote);
    },
  };
}
