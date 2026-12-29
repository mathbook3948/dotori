import { TOPIC, type Line, type Quote } from "../link/link";

export const QUOTE_KEPT = 20_000;
export const QUOTE_SHOWN = 300;

const EDGE_SPACE = /^\p{White_Space}+|\p{White_Space}+$/gu;
const END_SPACE = /\p{White_Space}+$/u;

function saidOf(line: Line): string {
  const said = line.text.replace(EDGE_SPACE, "");
  return said === "" ? line.files.map((file) => file.name).join(", ") : said;
}

export function quotable(line: Line): boolean {
  return saidOf(line) !== "";
}

function placeOf({ from, origin }: Line): Quote["saidIn"] {
  if (from !== undefined) {
    return { channel: TOPIC, place: `reply:${from.topic}` };
  }
  return origin === null
    ? undefined
    : { channel: origin.channel, place: origin.place };
}

export function quoteOf(line: Line): Quote {
  const said = [...saidOf(line)];
  const text =
    said.length > QUOTE_KEPT
      ? `${said.slice(0, QUOTE_KEPT).join("").replace(END_SPACE, "")}…`
      : said.join("");
  const by = line.origin?.channel === TOPIC ? "assistant" : line.speaker;
  const saidIn = placeOf(line);
  return { by, text, at: line.at, ...(saidIn === undefined ? {} : { saidIn }) };
}

export function openingOf(quote: Quote): string {
  return [...quote.text.replace(/…$/u, "")]
    .slice(0, QUOTE_SHOWN)
    .join("")
    .replace(END_SPACE, "");
}

export function quotedLine(
  lines: readonly Line[],
  quote: Quote,
): Line | undefined {
  return lines.findLast((line) => {
    const made = quoteOf(line);
    return (
      made.by === quote.by &&
      made.at === quote.at &&
      openingOf(made) === openingOf(quote)
    );
  });
}
