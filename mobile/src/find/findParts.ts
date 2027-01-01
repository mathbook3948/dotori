import {
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const FOUND_ROW = 59;
export const FOUND_EDGE = spacing.sm;
export const SEARCH_ICON = 15;
export const FOUND_ICON = 12;
const MARGIN = 2 * spacing.xl;
const TOPIC_WIDE = 140;

export function findParts(scheme: Scheme) {
  const palette = palettes[scheme];
  const faint = { color: palette.muted, ...typography.caption } as const;
  const row = {
    height: FOUND_ROW,
    justifyContent: "center",
    gap: spacing.ring,
    marginHorizontal: FOUND_EDGE,
    paddingHorizontal: spacing.md,
    borderRadius: rounded.sm,
  } as const;
  return {
    findRoom: {
      flex: 1,
      alignItems: "center",
      padding: MARGIN,
      backgroundColor: palette.scrim,
    },
    findCard: {
      width: "100%",
      maxWidth: size.find,
      maxHeight: "100%",
      borderTopWidth: 1,
      borderTopColor: palette.rim,
      borderRadius: rounded.lg,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
      overflow: "hidden",
    },
    findAsk: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.md,
      paddingLeft: spacing.xl,
      paddingRight: spacing.md,
      paddingVertical: spacing.sm,
    },
    findRows: {
      flexGrow: 0,
      flexShrink: 1,
      borderTopWidth: 1,
      borderTopColor: palette.line,
    },
    findRowsInside: { paddingVertical: FOUND_EDGE },
    findRow: row,
    findRowOn: { ...row, backgroundColor: palette.bubble },
    findRowHead: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.rise,
    },
    findRowWho: { flex: 1, minWidth: 0, ...faint },
    findRowTopic: { flexShrink: 1, maxWidth: TOPIC_WIDE, ...faint },
    findRowDay: faint,
    findNote: {
      alignItems: "center",
      paddingVertical: spacing.xl + spacing.xs,
      paddingHorizontal: spacing.xl,
      borderTopWidth: 1,
      borderTopColor: palette.line,
    },
    findNoteText: { color: palette.text, ...typography.body },
    stretch: {
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      bottom: 0,
      backgroundColor: palette.canvas,
    },
  } as const;
}
