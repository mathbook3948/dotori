import { palettes, rounded, size, spacing, type Scheme } from "../theme";

export const FILE_MARK = 18;
export const TAKE_OFF_ICON = 12;
const TAKE_OFF = 20;
const GAP = 10;

export function fileParts(scheme: Scheme) {
  const palette = palettes[scheme];
  const takeOff = {
    position: "absolute",
    top: spacing.xs,
    right: spacing.xs,
    width: TAKE_OFF,
    height: TAKE_OFF,
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.full,
    backgroundColor: palette.text,
  } as const;
  return {
    fileCard: {
      flexDirection: "row",
      alignItems: "center",
      gap: GAP,
      width: size["attachment-file"],
      height: size.attachment,
      paddingHorizontal: spacing.md,
      borderRadius: rounded.sm,
      backgroundColor: palette.bubble,
    },
    fileCardSaid: { flex: 1, minWidth: 0 },
    draftWide: {
      width: size.attachment,
      height: size.attachment,
      borderRadius: rounded.sm,
      backgroundColor: palette.bubble,
    },
    takeOffWide: takeOff,
    takeOffAway: { ...takeOff, opacity: 0 },
  } as const;
}
