import type { Icon } from "../page/Rows";

const PARTS: Readonly<Record<string, Icon>> = {
  recent: "time-outline",
  work: "briefcase-outline",
  projects: "code-slash-outline",
  people: "person-outline",
  life: "home-outline",
  money: "card-outline",
  devices: "desktop-outline",
};

const HEADINGS: Readonly<Record<string, Icon>> = {
  person: "person-outline",
  organization: "business-outline",
  place: "location-outline",
  thing: "cube-outline",
  pc: "desktop-outline",
  group: "people-outline",
};

export function partIcon(id: string): Icon {
  return PARTS[id] ?? "ellipsis-horizontal-circle-outline";
}

export function headingIcon(kind: string): Icon | null {
  return HEADINGS[kind] ?? null;
}
