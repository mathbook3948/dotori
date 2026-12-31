import type { SettingsPage, SettingsValue } from "../link/link";

type Runners = Extract<SettingsValue, { readonly kind: "runners" }>;

export function runnersOf(page: SettingsPage): Runners {
  for (const { value } of page.rows) {
    if (value.kind === "runners") {
      return value;
    }
  }
  return { kind: "runners", items: [], kinds: [], form: null };
}
