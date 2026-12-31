import { finds } from "../entries/filter";
import type { VaultItem } from "../link/link";

export const LONGEST_LABEL = 40;

export function typedHosts(text: string): readonly string[] {
  return text
    .split(/[,\s]+/)
    .map((host) => host.trim())
    .filter((host) => host !== "");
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
      ? finds(query, [item.name, ...item.hosts, item.username ?? ""])
      : finds(query, [item.site, item.host, item.username ?? ""]),
  );
}
