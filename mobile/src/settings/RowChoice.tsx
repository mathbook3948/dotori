import type { SettingsPart, SettingsRow } from "../link/link";
import { ChoiceSheet } from "../page/ChoiceSheet";
import { settings } from ".";

export function RowChoice({
  part,
  row,
  under,
  onClose,
}: {
  readonly part: SettingsPart;
  readonly row: SettingsRow;
  readonly under: string | null;
  readonly onClose: () => void;
}) {
  if (row.value.kind !== "choice") {
    return null;
  }
  return (
    <ChoiceSheet
      of="choice"
      title={row.label}
      under={under}
      chosen={row.value.chosen}
      options={row.value.options}
      onChoose={(option) => settings.set(part, row.id, option)}
      onClose={onClose}
    />
  );
}
