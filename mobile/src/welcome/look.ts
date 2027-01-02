import { StyleSheet } from "react-native";
import { moves } from "../character/look";
import { perScheme } from "../perScheme";
import {
  feature,
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const ICON = 20;
export const TILE_ICON = 15;
export const TILE = 28;
export const ROW = 48;
export const DOT = 6;
export const FACE = size.greeting;
export const FLIGHT_MS = 620;

export const TILE_INK = feature.icon;

export const face = moves(FACE);

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  const rim =
    scheme === "dark" ? { borderTopWidth: 1, borderTopColor: palette.rim } : {};
  const field = {
    ...rim,
    height: ROW,
    flexDirection: "row",
    alignItems: "center",
    paddingLeft: spacing.lg,
    paddingRight: spacing.sm,
    borderRadius: rounded.field,
    backgroundColor: palette.surface,
    boxShadow: soft(scheme, 1),
  } as const;
  const main = {
    height: ROW,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "center",
    gap: spacing.sm,
    borderRadius: rounded.field,
  } as const;
  const talk = {
    ...rim,
    marginTop: spacing.group,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.xl,
    gap: spacing.md,
    borderRadius: rounded.group,
    backgroundColor: palette.surface,
    boxShadow: soft(scheme, 1),
  } as const;
  const start = { ...main, backgroundColor: palette.text } as const;
  const foot = {
    paddingHorizontal: spacing.xl,
    paddingTop: spacing.md,
    paddingBottom: spacing.lg,
    gap: spacing.md,
  } as const;
  const form = {
    alignSelf: "center",
    width: "100%",
    maxWidth: size.form + spacing.xl * 2,
  } as const;
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    page: { flex: 1 },
    scroll: {
      flexGrow: 1,
      justifyContent: "center",
      paddingHorizontal: spacing.xl,
      paddingVertical: spacing.group,
    },
    hello: {
      marginTop: spacing.xl,
      color: palette.text,
      ...typography.display,
    },
    what: { marginTop: spacing.sm },
    whatText: { color: palette.muted, ...typography.title, fontWeight: "400" },
    talk,
    talkBeside: {
      ...talk,
      flexGrow: 1,
      flexShrink: 1,
      flexBasis: 0,
      maxWidth: size.walk,
      marginTop: 0,
      paddingHorizontal: spacing.xl,
      paddingVertical: spacing.group,
    },
    beside: {
      flexGrow: 1,
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "center",
      gap: spacing.group,
      padding: spacing.group,
    },
    greetedBeside: { width: size["greet-text"] - spacing.turn * 2 },
    asked: { alignItems: "flex-end" },
    ask: {
      maxWidth: "80%",
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.xl,
      backgroundColor: palette.bubble,
    },
    answered: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
    },
    tile: {
      width: TILE,
      height: TILE,
      marginTop: spacing.xs,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.md,
    },
    answer: { flex: 1, minWidth: 0, alignItems: "flex-start" },
    reply: {
      maxWidth: "92%",
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.xl,
      backgroundColor: palette.canvas,
    },
    said: { color: palette.text, ...typography.body },
    thinking: {
      position: "absolute",
      top: 0,
      left: 0,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.md,
      borderRadius: rounded.xl,
      backgroundColor: palette.canvas,
    },
    dots: { flexDirection: "row", gap: spacing.xs },
    dot: {
      width: DOT,
      height: DOT,
      borderRadius: rounded.full,
      backgroundColor: palette.muted,
    },
    foot,
    footBeside: { marginTop: spacing.turn },
    start,
    startBeside: { ...start, width: size.sidebar },
    startText: { color: palette.canvas, ...typography.title },
    faceSlot: { width: FACE, height: FACE },
    carried: {
      position: "absolute",
      top: 0,
      left: 0,
      transformOrigin: "bottom",
    },
    joinPage: {
      flex: 1,
      justifyContent: "center",
      paddingHorizontal: spacing.xl,
    },
    pageWide: { flex: 1, justifyContent: "center" },
    joinPageWide: { ...form, paddingHorizontal: spacing.xl },
    footWide: { ...foot, ...form, paddingTop: spacing.group },
    title: {
      marginTop: spacing.xl,
      color: palette.text,
      ...typography.heading,
    },
    hint: { marginTop: spacing.sm, color: palette.muted, ...typography.small },
    label: {
      marginTop: spacing.group,
      marginBottom: spacing.sm,
      color: palette.muted,
      ...typography.caption,
    },
    field,
    fieldWrong: {
      ...field,
      borderWidth: spacing.ring,
      borderTopWidth: spacing.ring,
      borderColor: palette.danger,
      borderTopColor: palette.danger,
      paddingLeft: spacing.lg - spacing.ring,
      paddingRight: spacing.sm - spacing.ring,
    },
    input: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      outlineStyle: "solid",
      outlineWidth: 0,
      ...typography.body,
    },
    iconButton: {
      width: ROW - spacing.md,
      height: ROW - spacing.md,
      alignItems: "center",
      justifyContent: "center",
    },
    failure: {
      marginTop: spacing.sm,
      color: palette.danger,
      ...typography.small,
    },
    buttons: { flexDirection: "row", alignItems: "center" },
    back: {
      height: ROW,
      paddingHorizontal: spacing.md,
      justifyContent: "center",
    },
    backText: { color: palette.muted, ...typography.body },
    main: { ...main, flex: 1, backgroundColor: palette.text },
    mainOff: { ...main, flex: 1, backgroundColor: palette.bubble },
    mainText: { color: palette.canvas, ...typography.title },
    mainTextOff: { color: palette.muted, ...typography.title },
  });
}

export const sheets = perScheme(sheet);

export type Sheet = (typeof sheets)["light"];
