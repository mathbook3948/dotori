const SYSTEMS: readonly (readonly [RegExp, string])[] = [
  [/iPhone/, "iPhone"],
  [/iPad/, "iPad"],
  [/Android/, "Android"],
  [/Windows/, "Windows"],
  [/Mac OS X/, "Mac"],
  [/Linux|CrOS/, "Linux"],
];

const BROWSERS: readonly (readonly [RegExp, string])[] = [
  [/Edg(?:e|A|iOS)?\//, "Edge"],
  [/SamsungBrowser\//, "Samsung Internet"],
  [/Whale\//, "Whale"],
  [/Firefox\/|FxiOS\//, "Firefox"],
  [/Chrome\/|CriOS\//, "Chrome"],
  [/Safari\//, "Safari"],
];

function first(
  agent: string,
  named: readonly (readonly [RegExp, string])[],
): string | null {
  return named.find(([mark]) => mark.test(agent))?.[1] ?? null;
}

export function browserName(agent: string): string {
  const said = [first(agent, SYSTEMS), first(agent, BROWSERS)].filter(
    (name) => name !== null,
  );
  return said.length === 0 ? "Browser" : said.join(" ");
}
