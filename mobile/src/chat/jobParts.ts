import { palettes, size, spacing, typography, type Scheme } from "../theme";

export const JOB_MARK = 16;
export const JOB_CHEVRON = 14;
const HEAD_GAP = 10;
const TITLE_TALL = 22;
const PC_WIDE = 160;

export function jobParts(scheme: Scheme) {
  const palette = palettes[scheme];
  return {
    jobFold: { gap: 0 },
    jobHead: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: HEAD_GAP,
    },
    jobHeadMark: { marginTop: spacing.ring + 1 },
    jobHeadWords: { flex: 1, minWidth: 0, gap: spacing.ring },
    jobHeadTitle: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
    },
    jobPc: {
      flexShrink: 0,
      maxWidth: PC_WIDE,
      color: palette.muted,
      ...typography.small,
      lineHeight: typography.body.lineHeight,
    },
    jobStopPlace: {
      width: size.button,
      height: TITLE_TALL,
      justifyContent: "center",
    },
    jobChevron: { marginTop: spacing.xs },
    jobDetails: {
      marginTop: spacing.md,
      gap: spacing.lg,
      paddingTop: spacing.md,
      borderTopWidth: 1,
      borderTopColor: palette.line,
    },
    jobDetail: { gap: spacing.rise },
    jobStep: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.md,
    },
    jobStepWhen: {
      color: palette.muted,
      ...typography.caption,
      lineHeight: typography.small.lineHeight,
    },
  } as const;
}
