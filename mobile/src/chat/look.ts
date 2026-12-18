import { isLiquidGlassAvailable } from "expo-glass-effect";
import { Platform, StyleSheet } from "react-native";
import { css } from "react-native-reanimated";
import { palettes, rounded, spacing, typography, type Scheme } from "../theme";

export const GLASS = isLiquidGlassAvailable();

export const INPUT_ROWS = Platform.select({ web: 1 });

export const ICON = 20;
export const BUTTON = 36;
export const PULL_TO_REPLY = 64;
export const MENU_WIDTH = 220;
export const MENU_ROW = 44;
export const AWAY_FROM_LATEST = 240;

const fadeIn = css.keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });

const grow = css.keyframes({
  from: { transform: [{ scale: 1 }] },
  to: { transform: [{ scale: 1.04 }] },
});

const rise = css.keyframes({
  from: { opacity: 0, transform: [{ scale: 0.92 }] },
  to: { opacity: 1, transform: [{ scale: 1 }] },
});

export const moving = css.create({
  scrim: {
    animationName: fadeIn,
    animationDuration: "160ms",
    animationFillMode: "both",
  },
  lifted: {
    animationName: grow,
    animationDuration: "220ms",
    animationTimingFunction: "ease-out",
    animationFillMode: "both",
  },
  menu: {
    animationName: rise,
    animationDuration: "180ms",
    animationDelay: "40ms",
    animationTimingFunction: "ease-out",
    animationFillMode: "both",
  },
});

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  const bubble = {
    borderRadius: rounded.xl,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
  };
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    lineArea: { flex: 1 },
    lines: { paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
    ownerRow: {
      flexDirection: "row",
      justifyContent: "flex-end",
      paddingVertical: spacing.xs,
    },
    assistantRow: {
      flexDirection: "row",
      justifyContent: "flex-start",
      paddingVertical: spacing.xs,
    },
    ownerBubble: {
      ...bubble,
      maxWidth: "80%",
      backgroundColor: palette.bubble,
    },
    assistantBubble: {
      ...bubble,
      maxWidth: "90%",
      paddingHorizontal: 0,
    },
    replyMark: {
      position: "absolute",
      right: 0,
      top: 0,
      bottom: 0,
      justifyContent: "center",
    },
    lineText: { color: palette.text, ...typography.body },
    quote: {
      borderLeftWidth: 2,
      borderLeftColor: palette.primary,
      paddingLeft: spacing.sm,
      marginBottom: spacing.xs,
    },
    quoteBy: { color: palette.text, ...typography.caption, fontWeight: 600 },
    quoteText: { color: palette.muted, ...typography.caption },
    toLatest: {
      position: "absolute",
      right: spacing.lg,
      bottom: spacing.md,
      width: BUTTON,
      height: BUTTON,
      borderRadius: rounded.full,
      alignItems: "center",
      justifyContent: "center",
      borderWidth: 1,
      borderColor: palette.line,
      backgroundColor: palette.raised,
    },
    composerArea: {
      paddingHorizontal: spacing.md,
      paddingTop: spacing.xs,
      paddingBottom: spacing.sm,
    },
    composer: {
      borderRadius: rounded.composer,
      borderWidth: 1,
      borderColor: palette.line,
      paddingLeft: spacing.lg,
      paddingRight: spacing.xs,
      paddingVertical: spacing.xs,
      gap: spacing.xs,
    },
    solid: { backgroundColor: palette.surface },
    replying: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingTop: spacing.xs,
    },
    replyingSaid: { flex: 1 },
    typing: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
    input: {
      flex: 1,
      color: palette.text,
      paddingVertical: spacing.sm,
      outlineStyle: "solid",
      outlineWidth: 0,
      ...typography.body,
    },
    send: {
      width: BUTTON,
      height: BUTTON,
      borderRadius: rounded.full,
      alignItems: "center",
      justifyContent: "center",
      backgroundColor: palette.primary,
    },
    sendOff: {
      width: BUTTON,
      height: BUTTON,
      borderRadius: rounded.full,
      alignItems: "center",
      justifyContent: "center",
      backgroundColor: palette.line,
    },
    iconButton: {
      width: BUTTON,
      height: BUTTON,
      alignItems: "center",
      justifyContent: "center",
    },
    overlay: { ...StyleSheet.absoluteFill },
    scrim: { ...StyleSheet.absoluteFill, backgroundColor: palette.scrim },
    lifted: { position: "absolute" },
    liftedAssistant: {
      ...bubble,
      backgroundColor: palette.raised,
    },
    menuPlace: { position: "absolute" },
    menu: {
      width: MENU_WIDTH,
      paddingVertical: spacing.xs,
      borderRadius: rounded.lg,
      borderWidth: 1,
      borderColor: palette.line,
      overflow: "hidden",
    },
    solidMenu: { backgroundColor: palette.raised },
    menuItem: {
      height: MENU_ROW,
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "space-between",
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
    },
    menuText: { color: palette.text, ...typography.body },
  });
}

export type Sheet = ReturnType<typeof sheet>;

export const sheets = { light: sheet("light"), dark: sheet("dark") };
