import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";

export const SETTING = "/setting";

export function settingFor(part: SettingsPart) {
  return { pathname: SETTING, params: { part } } as const;
}

export function connectorsOf(
  page: SettingsPage | null,
): readonly SettingsRow[] {
  return (page?.rows ?? []).filter((row) => row.value.kind === "choice");
}

export const ABOUT = "/about";

export const PC_ROW = "pc";

export const CHAT_MODEL = "chat_model";

export const CHAT_BY = "chat_by";
