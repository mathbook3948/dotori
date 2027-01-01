import { palettes, rounded, spacing, typography, type Scheme } from "../theme";

export const FOLD_CHEVRON = 12;

export function askParts(scheme: Scheme) {
  const palette = palettes[scheme];
  return {
    overMain: { opacity: 0.9 },
    foldButton: {
      flexDirection: "row",
      alignItems: "center",
      alignSelf: "flex-start",
      gap: spacing.xs,
      marginHorizontal: spacing.xs - spacing.rise - spacing.xs,
      paddingHorizontal: spacing.rise,
      paddingVertical: spacing.ring,
      borderRadius: rounded.sm,
    },
    askTool: { flexDirection: "row", alignItems: "center", gap: spacing.rise },
    askServer: {
      paddingHorizontal: spacing.rise,
      borderRadius: spacing.xs,
      backgroundColor: palette.canvas,
      color: palette.muted,
      ...typography.caption,
      lineHeight: typography.body.lineHeight,
      fontWeight: 600,
    },
    askToolName: {
      color: palette.text,
      ...typography.code,
      fontSize: typography.caption.fontSize,
      lineHeight: typography.body.lineHeight,
    },
    askAbout: { gap: spacing.xs },
    askCodeName: {
      color: palette.text,
      ...typography.code,
      fontSize: typography.body.fontSize,
      lineHeight: typography.body.lineHeight,
      fontWeight: 600,
    },
    askFields: { gap: spacing.sm },
    askRecords: { gap: spacing.xs },
    askRecordsFolded: {
      gap: spacing.xs,
      paddingTop: spacing.md,
      borderTopWidth: 1,
      borderTopColor: palette.line,
    },
    askRecord: { flexDirection: "row", gap: spacing.sm },
    askRecordWhen: {
      color: palette.muted,
      ...typography.code,
      fontSize: typography.caption.fontSize,
      lineHeight: typography.small.lineHeight,
    },
    askRecordSaid: { flex: 1, color: palette.text, ...typography.small },
    failedLineTime: { color: palette.muted, ...typography.caption },
    askSpace: { flex: 1, minWidth: 0 },
  } as const;
}
