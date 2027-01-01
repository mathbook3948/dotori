import {
  palettes,
  rounded,
  size,
  spacing,
  typography,
  type Scheme,
} from "../theme";

const TIGHT = spacing.rise;

export function deskParts(scheme: Scheme) {
  const palette = palettes[scheme];
  const meta = {
    position: "absolute",
    bottom: TIGHT,
    flexDirection: "row",
    alignItems: "center",
    gap: spacing.xs,
  } as const;
  return {
    over: { backgroundColor: palette.bubble },
    overRow: { backgroundColor: palette.selection },
    stripButton: {
      width: size.button,
      height: size.button,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.sm,
    },
    headCover: {
      position: "absolute",
      top: 0,
      left: 0,
      right: 0,
      backgroundImage: `linear-gradient(${palette.canvas} calc(100% - ${String(spacing.turn)}px), ${palette.canvas}00)`,
    },
    topicModalCancelTextWide: {
      color: palette.text,
      ...typography.body,
      fontWeight: 500,
    },
    sendText: {
      color: palette.canvas,
      ...typography.body,
      fontWeight: 700,
    },
    sendTextOff: {
      color: palette.muted,
      ...typography.body,
      fontWeight: 700,
    },
    lineWords: { userSelect: "text" },
    lineMeta: { ...meta, left: 0 },
    lineMetaOwner: { ...meta, right: 0 },
    lineMetaCopy: {
      width: size["button-small"],
      height: size["button-small"],
      alignItems: "center",
      justifyContent: "center",
      marginLeft: (size["button-small-icon"] - size["button-small"]) / 2,
      borderRadius: rounded.sm,
    },
    lineMetaText: { color: palette.muted, ...typography.caption },
    shelfTop: { height: spacing.turn + spacing.ring },
    shelf: { flex: 1 },
    shelfBody: { gap: spacing.lg, paddingHorizontal: spacing.sm },
    shelfHead: {
      flexDirection: "row",
      alignItems: "center",
      gap: TIGHT,
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    shelfHeadText: {
      flex: 1,
      color: palette.muted,
      ...typography.caption,
      lineHeight: typography.body.lineHeight,
      fontWeight: 500,
    },
    shelfEmpty: {
      color: palette.muted,
      ...typography.small,
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.md,
    },
    shelfRows: { gap: spacing.xs },
    shelfRow: {
      paddingHorizontal: spacing.sm,
      paddingVertical: TIGHT,
      borderRadius: rounded.md,
    },
    shelfTitle: { color: palette.text, ...typography.small },
    shelfUnder: { color: palette.muted, ...typography.caption },
    shelfFoot: { padding: spacing.sm },
    shelfSettings: {
      flexDirection: "row",
      alignItems: "center",
      gap: TIGHT,
      paddingHorizontal: spacing.sm,
      paddingVertical: TIGHT,
      borderRadius: rounded.md,
    },
  } as const;
}
