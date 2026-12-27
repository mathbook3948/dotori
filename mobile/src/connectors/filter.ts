import type {
  ConnectorField,
  ConnectorItem,
  ConnectorNote,
  ConnectorPreset,
  SettingsOption,
  SiteIcon,
} from "../link/link";

function finds(query: string, texts: readonly string[]): boolean {
  const terms = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter((word) => word !== "");
  if (terms.length === 0) {
    return true;
  }
  const lowered = texts.map((text) => text.toLowerCase());
  return terms.every((term) => lowered.some((text) => text.includes(term)));
}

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

export function iconOf(
  icons: ReadonlyMap<string, SiteIcon>,
  key: string | null,
): SiteIcon | null {
  return key === null ? null : (icons.get(key) ?? null);
}

export function initialOf(label: string): string {
  const [first] = Array.from(label.trim());
  return (first ?? "?").toUpperCase();
}

export function shortUrl(url: string): string {
  const stripped = url.replace(/^https:\/\//i, "").replace(/\/+$/, "");
  return stripped === "" ? url : stripped;
}

export function askLabelOf(
  options: readonly SettingsOption[],
  ask: string,
  fallback: string,
): string {
  return options.find((option) => option.id === ask)?.label ?? fallback;
}

export function badConnectorField(
  note: ConnectorNote | null,
  field: ConnectorField,
): boolean {
  return note?.field === field;
}
