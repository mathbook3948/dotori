import type { SettingsRow } from "../link/link";

export type Messenger = {
  readonly id: string;
  readonly on: boolean;
  readonly row: SettingsRow;
  readonly needs: readonly SettingsRow[];
};

export function messengersOf(
  rows: readonly SettingsRow[],
): readonly Messenger[] {
  return rows
    .filter((row) => row.value.kind === "switch")
    .map((row) => ({
      id: row.id,
      on: row.value.kind === "switch" && row.value.on,
      row,
      needs: rows.filter((need) => need.id.startsWith(`${row.id}:`)),
    }));
}
