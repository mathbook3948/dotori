import { finds } from "../entries/filter";
import type { ConnectorItem, ConnectorPreset } from "../link/link";

export function shownConnectors(
  items: readonly ConnectorItem[],
  query: string,
): readonly ConnectorItem[] {
  if (query.trim() === "") {
    return items;
  }
  return items.filter((item) => {
    if (item.kind === "mcp") {
      return finds(query, [
        item.name,
        item.location,
        item.askLabel,
        item.status?.text ?? "",
      ]);
    }
    if (item.kind === "script") {
      return finds(query, [
        item.name,
        item.description,
        item.hosts,
        item.askLabel,
        item.status?.text ?? "",
      ]);
    }
    return finds(query, [item.name, item.status]);
  });
}

export function shownPresets(
  presets: readonly ConnectorPreset[],
  query: string,
): readonly ConnectorPreset[] {
  if (query.trim() === "") {
    return presets;
  }
  return presets.filter((preset) =>
    finds(query, [preset.id, preset.title, preset.about, preset.address]),
  );
}

export function shortUrl(url: string): string {
  const stripped = url.replace(/^https:\/\//i, "").replace(/\/+$/, "");
  return stripped === "" ? url : stripped;
}
