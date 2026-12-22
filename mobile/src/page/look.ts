import { StyleSheet } from "react-native";
import {
  palettes,
  rounded,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const HEAD_BUTTON = 40;
export const HEAD = 56;
export const ROW = 56;
export const PAGE_ICON = 22;
export const STATE_ICON = 40;
export const CHEVRON = 16;
export const LINES = 220;
export const BAR = 14;

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  const row = {
    minHeight: ROW,
    flexDirection: "row",
    alignItems: "center",
    gap: spacing.md,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
  } as const;
  const grows = { flexGrow: 1, flexShrink: 1, flexBasis: "auto" } as const;
  const segment = {
    ...grows,
    alignItems: "center",
    paddingVertical: spacing.sm,
    paddingHorizontal: spacing.md,
    borderRadius: rounded.full,
  } as const;
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    head: {
      height: HEAD,
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "space-between",
      paddingHorizontal: spacing.lg,
    },
    headButton: {
      width: HEAD_BUTTON,
      height: HEAD_BUTTON,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    headTitle: {
      position: "absolute",
      left: HEAD_BUTTON + spacing.xl,
      right: HEAD_BUTTON + spacing.xl,
      color: palette.text,
      ...typography.title,
      textAlign: "center",
      pointerEvents: "none",
    },
    headSide: { flexDirection: "row", gap: spacing.sm },
    body: {
      gap: spacing.xl,
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
      paddingBottom: spacing.group,
    },
    list: {
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
      paddingBottom: spacing.group,
    },
    gap: { height: spacing.xl },
    group: {
      paddingVertical: spacing.xs,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.group,
      backgroundColor: palette.surface,
      overflow: "hidden",
    },
    groupAway: {
      paddingVertical: spacing.xs,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.group,
      backgroundColor: palette.surface,
      overflow: "hidden",
      opacity: 0.55,
    },
    row,
    rowPressed: { ...row, backgroundColor: palette.bubble },
    stacked: {
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
    },
    named: { flexShrink: 0, maxWidth: "62%", gap: spacing.ring },
    namedWide: { ...grows, gap: spacing.ring },
    label: { color: palette.text, ...typography.title, fontWeight: 500 },
    under: { color: palette.muted, ...typography.small },
    value: {
      ...grows,
      color: palette.muted,
      ...typography.body,
      textAlign: "right",
    },
    input: {
      ...grows,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
      textAlign: "right",
      padding: 0,
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    lines: {
      minHeight: LINES,
      color: palette.text,
      ...typography.body,
      padding: spacing.lg,
      textAlignVertical: "top",
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    segments: {
      flexDirection: "row",
      gap: spacing.xs,
      padding: spacing.ring,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    segment,
    segmentOn: {
      ...segment,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 0.6),
    },
    segmentText: { color: palette.muted, ...typography.small, fontWeight: 500 },
    segmentTextOn: {
      color: palette.text,
      ...typography.small,
      fontWeight: 600,
    },
    sheetHead: {
      gap: spacing.xs,
      paddingHorizontal: spacing.sm,
      paddingBottom: spacing.lg,
    },
    sheetTitle: { color: palette.text, ...typography.heading, fontWeight: 700 },
    sheetUnder: { color: palette.muted, ...typography.body },
    sheetBody: { paddingBottom: spacing.xl },
    choiceText: {
      flexGrow: 1,
      flexShrink: 1,
      color: palette.text,
      ...typography.title,
      fontWeight: 500,
    },
    shelfName: {
      color: palette.muted,
      ...typography.small,
      fontWeight: 600,
      paddingHorizontal: spacing.lg,
      paddingBottom: spacing.sm,
    },
    footer: {
      color: palette.muted,
      ...typography.small,
      textAlign: "center",
      paddingTop: spacing.xl,
    },
    note: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette["danger-soft"],
    },
    noteText: { color: palette.danger, ...typography.small, fontWeight: 500 },
    state: {
      flex: 1,
      alignItems: "center",
      justifyContent: "center",
      gap: spacing.md,
      paddingHorizontal: spacing.turn,
      paddingBottom: spacing.turn,
    },
    stateText: {
      color: palette.text,
      ...typography.title,
      textAlign: "center",
    },
    bars: { ...row },
    barLabel: {
      width: "32%",
      height: BAR,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    barValue: {
      marginLeft: "auto",
      width: "22%",
      height: BAR,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
  });
}

export const pageSheets = { light: sheet("light"), dark: sheet("dark") };

export type PageSheet = (typeof pageSheets)["light"];
