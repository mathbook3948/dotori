import type { Line, Link, LinkEvent } from "./link";

export type WindowLine = {
  readonly say: (line: string) => boolean;
  readonly next: () => Promise<string | undefined>;
  readonly close: () => void;
};

const SPEAKERS: ReadonlyMap<string, Line["speaker"]> = new Map([
  ["owner", "owner"],
  ["reply", "assistant"],
]);

export function heardLine(heard: string, id: string): Line | null {
  const said: unknown = JSON.parse(heard);
  if (typeof said !== "object" || said === null) {
    return null;
  }
  const kind = "kind" in said ? said.kind : null;
  const text = "text" in said ? said.text : null;
  const speaker = typeof kind === "string" ? SPEAKERS.get(kind) : undefined;
  if (speaker === undefined || typeof text !== "string") {
    return null;
  }
  return { id, speaker, text };
}

export function rustLink(line: WindowLine): Link {
  const receivers = new Set<(event: LinkEvent) => void>();
  let count = 0;

  async function hear() {
    for (
      let heard = await line.next();
      heard !== undefined;
      heard = await line.next()
    ) {
      const shown = heardLine(heard, String(count + 1));
      if (shown === null) {
        continue;
      }
      count += 1;
      for (const receive of receivers) {
        receive({ kind: "line", line: shown });
      }
    }
  }

  void hear();

  return {
    open(receive) {
      receivers.add(receive);
      return () => {
        receivers.delete(receive);
      };
    },
    say(text) {
      return line.say(JSON.stringify({ kind: "say", text }));
    },
    close() {
      receivers.clear();
      line.close();
    },
  };
}
