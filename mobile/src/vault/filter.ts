import type { SiteIcon, VaultItem } from "../link/link";

export const LONGEST_LABEL = 40;

export function typedHosts(text: string): readonly string[] {
  return text
    .split(/[,\s]+/)
    .map((host) => host.trim())
    .filter((host) => host !== "");
}

function finds(query: string, texts: readonly string[]): boolean {
  const words = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter((word) => word !== "");
  if (words.length === 0) {
    return true;
  }
  const lowered = texts.map((text) => text.toLowerCase());
  return words.every((word) => lowered.some((text) => text.includes(word)));
}

export function shownVault(
  items: readonly VaultItem[],
  query: string,
): readonly VaultItem[] {
  if (query.trim() === "") {
    return items;
  }
  return items.filter((item) =>
    item.kind === "secret"
      ? finds(query, [item.name, ...item.hosts])
      : finds(query, [item.site, item.host, item.username ?? ""]),
  );
}

export function initialOf(label: string): string {
  const [first] = Array.from(label.trim());
  return (first ?? "?").toUpperCase();
}

export function iconOf(
  icons: ReadonlyMap<string, SiteIcon>,
  host: string,
): SiteIcon | null {
  return icons.get(host) ?? null;
}
