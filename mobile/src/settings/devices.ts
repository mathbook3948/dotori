import type { SettingsRow, SettingsValue } from "../link/link";
import { size } from "../theme";
import { settings } from ".";

export const DEVICES_PART = "devices";

type Devices = Extract<SettingsValue, { readonly kind: "devices" }>;

export function sayDevices(row: string, value: string) {
  settings.set(DEVICES_PART, row, value);
}

export function devicesOf(rows: readonly SettingsRow[]): Devices {
  for (const { value } of rows) {
    if (value.kind === "devices") {
      return value;
    }
  }
  return { kind: "devices", items: [], invite: null, note: null };
}

export function qrSide(modules: number): number {
  return Math.max(1, Math.floor(size.qr / modules)) * modules;
}
