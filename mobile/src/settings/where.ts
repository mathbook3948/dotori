import type { SettingsPart } from "../link/link";

export const SETTING = "/setting";

export function settingFor(part: SettingsPart) {
  return { pathname: SETTING, params: { part } } as const;
}

export const ABOUT = "/about";

export const PC_ROW = "pc";

export const CHAT_MODEL = "chat_model";

export const CHAT_BY = "chat_by";

export const PROVIDER = "provider";

export const VERSION = "version";

export const ISSUES = "issues";

export const UPDATE = "update";
