import type { Line, Link, LinkEvent, Quote } from "./link";

export const REPLY_DELAY_MS = 300;

export function fakeLink(): Link {
  const receivers = new Set<(event: LinkEvent) => void>();
  let count = 0;

  function broadcast(
    speaker: Line["speaker"],
    text: string,
    quote: Quote | null,
  ) {
    count += 1;
    const event: LinkEvent = {
      kind: "line",
      line: { id: String(count), speaker, text, at: Date.now(), quote },
    };
    for (const receive of receivers) {
      receive(event);
    }
  }

  return {
    open(receive) {
      receivers.add(receive);
      return () => {
        receivers.delete(receive);
      };
    },
    say(text, quote) {
      broadcast("owner", text, quote);
      setTimeout(
        () => broadcast("assistant", `${text}?`, null),
        REPLY_DELAY_MS,
      );
      return true;
    },
    close() {
      receivers.clear();
    },
  };
}
