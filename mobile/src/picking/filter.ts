import type { SettingsOption } from "../link/link";

const APART = /[^\p{L}\p{N}]/gu;

function loose(text: string): string {
  return text.toLowerCase().replaceAll(APART, "");
}

export function matching(
  options: readonly SettingsOption[],
  query: string,
): readonly SettingsOption[] {
  const sought = loose(query);
  return sought === ""
    ? options
    : options.filter(({ id, label, also = "" }) =>
        // react-doctor-disable-next-line react-doctor/js-set-map-lookups
        [id, label, also].some((text) => loose(text).includes(sought)),
      );
}
