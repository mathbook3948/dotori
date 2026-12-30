import type { SiteIcon } from "../link/link";

export function finds(query: string, texts: readonly string[]): boolean {
  const terms = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter((word) => word !== "");
  const lowered = texts.map((text) => text.toLowerCase());
  return terms.every((term) => lowered.some((text) => text.includes(term)));
}

export function initialOf(label: string): string {
  const [first] = Array.from(label.trim());
  return (first ?? "?").toUpperCase();
}

export function iconOf(
  icons: ReadonlyMap<string, SiteIcon>,
  key: string | null,
): SiteIcon | null {
  return key === null ? null : (icons.get(key) ?? null);
}
