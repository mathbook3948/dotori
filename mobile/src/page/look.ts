import { StyleSheet } from "react-native";
import { perScheme } from "../perScheme";
import {
  inkOn,
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const HEAD_BUTTON = 44;
export const HEAD = 56;
export const HEAD_FADE = HEAD + spacing.md;
export const ROW = 56;
export const PAGE_ICON = 22;
export const CONFIRM_BUTTON = 44;
export const EMPTY_ICON = 28;
export const ABOUT_FACE = 96;
export const CHEVRON = 16;
export const LINES = 220;
export const BAR = 14;
const GRIP_WIDE = 36;
const GRIP_TALL = 5;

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
  const choice = { ...row, paddingHorizontal: spacing.xl } as const;
  const frame = { flex: 1 } as const;
  const rim =
    scheme === "dark" ? { borderTopWidth: 1, borderTopColor: palette.rim } : {};
  const grows = { flexGrow: 1, flexShrink: 1, flexBasis: "auto" } as const;
  const card = {
    borderWidth: 1,
    borderColor: palette.line,
    borderRadius: rounded.group,
    backgroundColor: palette.surface,
  } as const;
  const group = {
    ...card,
    paddingVertical: spacing.xs,
    overflow: "hidden",
  } as const;
  const answer = {
    flex: 1,
    height: CONFIRM_BUTTON,
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.lg,
  } as const;
  const answerWide = {
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.rise,
    borderRadius: rounded.sm,
  } as const;
  const dialog = {
    width: "100%",
    flexShrink: 1,
    marginVertical: spacing.group,
    borderRadius: rounded.group,
    backgroundColor: palette.surface,
    boxShadow: soft(scheme, 2),
    overflow: "hidden",
    ...rim,
  } as const;
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    frame,
    frameWide: {
      ...frame,
      alignItems: "center",
      padding: spacing.group,
      backgroundColor: palette.scrim,
    },
    frameUnder: { display: "none" },
    card: {
      ...frame,
      ...rim,
      width: "100%",
      maxWidth: size.page + spacing.group * 2,
      paddingHorizontal: spacing.lg,
      borderRadius: rounded.group,
      backgroundColor: palette.canvas,
      boxShadow: soft(scheme, 2),
      overflow: "hidden",
    },
    head: {
      height: HEAD,
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "space-between",
      paddingHorizontal: spacing.lg,
      zIndex: 1,
    },
    headFade: {
      position: "absolute",
      left: 0,
      right: 0,
      backgroundImage: `linear-gradient(${palette.canvas}E6, ${palette.canvas}E6 55%, ${palette.canvas}00)`,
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
    group,
    groupAway: { ...group, opacity: 0.55 },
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
    sheetRoot: { ...grows },
    sheetSpot: StyleSheet.absoluteFill,
    sheetRoom: { flex: 1, justifyContent: "flex-end" },
    sheetRoomWide: {
      flex: 1,
      alignItems: "center",
      justifyContent: "center",
      paddingHorizontal: spacing.group,
    },
    sheetGripWide: { height: spacing.xl },
    sheetGrip: {
      alignSelf: "center",
      width: GRIP_WIDE,
      height: GRIP_TALL,
      marginTop: spacing.sm,
      marginBottom: spacing.md,
      borderRadius: rounded.full,
      backgroundColor: palette.line,
    },
    sheet: {
      maxHeight: "85%",
      borderTopLeftRadius: rounded.group,
      borderTopRightRadius: rounded.group,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 2),
      ...rim,
    },
    sheetWide: {
      ...dialog,
      maxWidth: size.form,
      borderRadius: rounded.lg,
    },
    sheetRoomy: { ...dialog, maxWidth: size.walk },
    sheetHead: {
      gap: spacing.xs,
      paddingHorizontal: spacing.xl,
      paddingBottom: spacing.md,
    },
    sheetTitle: { color: palette.text, ...typography.heading, fontWeight: 700 },
    sheetUnder: { color: palette.muted, ...typography.body },
    sheetList: { flexGrow: 0 },
    sheetBody: { paddingBottom: spacing.lg },
    confirmButtons: {
      flexDirection: "row",
      gap: spacing.sm,
      paddingHorizontal: spacing.xl,
      paddingTop: spacing.sm,
      paddingBottom: spacing.lg,
    },
    confirmNo: { ...answer, backgroundColor: palette.canvas },
    confirmNoText: { color: palette.text, ...typography.body, fontWeight: 500 },
    confirmYes: { ...answer, backgroundColor: palette.danger },
    confirmYesText: {
      color: inkOn(palette, palette.danger),
      ...typography.body,
      fontWeight: 600,
    },
    confirmHeadWide: { gap: spacing.sm, paddingHorizontal: spacing.xl },
    confirmTitleWide: { color: palette.text, ...typography.title },
    confirmName: { color: palette.muted, ...typography.body },
    confirmButtonsWide: {
      flexDirection: "row",
      justifyContent: "flex-end",
      gap: spacing.sm,
      paddingHorizontal: spacing.xl,
      paddingTop: spacing.sm + spacing.md,
      paddingBottom: spacing.xl,
    },
    confirmNoWide: { ...answerWide, backgroundColor: palette.bubble },
    confirmYesWide: { ...answerWide, backgroundColor: palette.text },
    confirmYesTextWide: {
      color: palette.canvas,
      ...typography.body,
      fontWeight: 600,
    },
    choice,
    choicePressed: { ...choice, backgroundColor: palette.bubble },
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
    note: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette["danger-soft"],
    },
    noteText: { color: palette.danger, ...typography.small, fontWeight: 500 },
    emptyCard: {
      ...card,
      alignItems: "center",
      marginHorizontal: spacing.lg,
      marginTop: spacing.sm,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.xl,
    },
    emptyText: {
      color: palette.muted,
      ...typography.body,
      textAlign: "center",
    },
    aboutHead: {
      alignItems: "center",
      gap: spacing.xs,
      paddingBottom: spacing.xl,
    },
    aboutName: { color: palette.text, ...typography.heading },
    aboutVersion: { color: palette.muted, ...typography.body },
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

export const pageSheets = perScheme(sheet);

export type PageSheet = (typeof pageSheets)["light"];
