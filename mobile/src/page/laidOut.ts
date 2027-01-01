import type { SettingsOption } from "../link/link";
import { tokens } from "../theme.gen";

const { size, spacing } = tokens;

export type LaidOut = SettingsOption & {
  readonly left: number;
  readonly width: number;
};

export function laidOut(
  options: readonly SettingsOption[],
  drawn: (label: string) => number,
): readonly LaidOut[] {
  const own = options.map(({ label }) => drawn(label) + 2 * spacing.xl);
  const alike = own.every((width) => width <= size.choice);
  const widths = alike ? own.map(() => size.choice) : own;
  return options.map((option, at) => ({
    ...option,
    left: widths.slice(0, at).reduce((left, width) => left + width, 0),
    width: widths[at] ?? 0,
  }));
}
