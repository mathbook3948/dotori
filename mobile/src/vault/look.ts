import { StyleSheet } from "react-native";
import {
  inkOn,
  palettes,
  rounded,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const MARK_SIDE = 36;
export const MARK_PICTURE = 20;
export const SAVE_HEIGHT = 48;

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  const card = {
    flexGrow: 0,
    borderWidth: 1,
    borderColor: palette.line,
    borderRadius: rounded.group,
    backgroundColor: palette.surface,
    overflow: "hidden",
  } as const;
  const row = {
    flexDirection: "row",
    alignItems: "center",
    gap: spacing.md,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
    backgroundColor: palette.surface,
  } as const;
  const input = {
    color: palette.text,
    ...typography.body,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    borderWidth: 1,
    borderColor: palette.line,
    borderRadius: rounded.lg,
    backgroundColor: palette.canvas,
    outlineStyle: "solid",
    outlineWidth: 0,
  } as const;
  const save = {
    height: SAVE_HEIGHT,
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.lg,
    backgroundColor: palette.text,
  } as const;
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    listPage: {
      flex: 1,
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
      paddingBottom: spacing.xl,
    },
    sheetRoot: { flexGrow: 1, flexShrink: 1, flexBasis: "auto" },
    body: {
      gap: spacing.xl,
      paddingHorizontal: spacing.lg,
      paddingTop: spacing.sm,
      paddingBottom: spacing.group,
    },
    note: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette["danger-soft"],
    },
    noteText: { color: palette.danger, ...typography.small, fontWeight: 500 },
    about: {
      color: palette.muted,
      ...typography.small,
      paddingHorizontal: spacing.xs,
    },
    search: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.full,
      backgroundColor: palette.surface,
    },
    searchInput: {
      flex: 1,
      color: palette.text,
      paddingVertical: spacing.sm,
      outlineStyle: "solid",
      outlineWidth: 0,
      ...typography.body,
    },
    searchClear: {
      width: MARK_SIDE,
      height: MARK_SIDE,
      alignItems: "center",
      justifyContent: "center",
    },
    header: {
      gap: spacing.md,
      paddingBottom: spacing.md,
    },
    card,
    cardAway: { ...card, opacity: 0.55 },
    seam: {
      height: 1,
      backgroundColor: palette.line,
    },
    row,
    rowPressed: { ...row, backgroundColor: palette.bubble },
    mark: {
      width: MARK_SIDE,
      height: MARK_SIDE,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.md,
      backgroundColor: palette.bubble,
    },
    markPicture: {
      width: MARK_PICTURE,
      height: MARK_PICTURE,
    },
    markLetter: {
      color: palette.muted,
      ...typography.title,
      fontWeight: 600,
    },
    main: {
      flex: 1,
      minWidth: 0,
      gap: spacing.ring,
    },
    name: {
      color: palette.text,
      ...typography.body,
      fontWeight: 600,
    },
    host: {
      color: palette.muted,
      ...typography.caption,
    },
    accountRow: {
      paddingTop: spacing.xs,
      gap: spacing.ring,
    },
    account: {
      color: palette.text,
      ...typography.small,
    },
    detail: {
      color: palette.muted,
      ...typography.caption,
    },
    detailTrusted: {
      color: palette.ok,
      ...typography.caption,
      fontWeight: 500,
    },
    itemHead: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.md,
      paddingHorizontal: spacing.xs,
    },
    itemTitle: {
      color: palette.text,
      ...typography.title,
      fontWeight: 600,
    },
    formCard: {
      ...card,
      padding: spacing.lg,
      gap: spacing.lg,
    },
    formCardAway: {
      ...card,
      padding: spacing.lg,
      gap: spacing.lg,
      opacity: 0.55,
    },
    field: {
      gap: spacing.xs,
    },
    fieldLabel: {
      color: palette.text,
      ...typography.small,
      fontWeight: 600,
    },
    input,
    inputBad: {
      ...input,
      borderColor: palette.danger,
    },
    toggleRow: {
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "space-between",
      gap: spacing.md,
      paddingTop: spacing.xs,
    },
    toggleText: {
      flex: 1,
      gap: spacing.ring,
    },
    save,
    saveOff: {
      ...save,
      backgroundColor: palette.bubble,
    },
    saveText: {
      color: inkOn(palette, palette.text),
      ...typography.body,
      fontWeight: 600,
    },
    saveOffText: {
      color: palette.muted,
      ...typography.body,
      fontWeight: 600,
    },
  });
}

export const vaultSheets = { light: sheet("light"), dark: sheet("dark") };

export type VaultSheet = (typeof vaultSheets)["light"];
