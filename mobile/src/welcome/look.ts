import { StyleSheet } from "react-native";
import { css } from "react-native-reanimated";
import { moves } from "../character/look";
import {
  feature,
  motion,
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

export const GREET_FIRST = 400;
export const GREET_EVERY = 1200;
export const GREET_HEARD = 250;
export const GREET_THINKS = 600;

export const TILES = [feature.time, feature.web, feature.files] as const;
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
    talk: {
      ...rim,
      marginTop: spacing.group,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.xl,
      gap: spacing.md,
      borderRadius: rounded.group,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
    },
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
    foot: {
      paddingHorizontal: spacing.xl,
      paddingTop: spacing.md,
      paddingBottom: spacing.lg,
      gap: spacing.md,
    },
    start: { ...main, backgroundColor: palette.text },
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

export const sheets = { light: sheet("light"), dark: sheet("dark") };

export type Sheet = (typeof sheets)["light"];

const fadeDown = css.keyframes({
  from: { opacity: 0, transform: [{ translateY: -spacing.md }] },
  to: { opacity: 1, transform: [{ translateY: 0 }] },
});

const rise = css.keyframes({
  from: { opacity: 0, transform: [{ translateY: spacing.rise }] },
  to: { opacity: 1, transform: [{ translateY: 0 }] },
});

const passing = css.keyframes({
  "0%": { opacity: 0 },
  "25%": { opacity: 1 },
  "75%": { opacity: 1 },
  "100%": { opacity: 0 },
});

const breathe = css.keyframes({
  "0%": { opacity: 0.35 },
  "50%": { opacity: 1 },
  "100%": { opacity: 0.35 },
});

function slide(from: number) {
  return css.keyframes({
    from: { opacity: 0, transform: [{ translateX: from }] },
    to: { opacity: 1, transform: [{ translateX: 0 }] },
  });
}

function arriving(delay: number) {
  return {
    animationName: rise,
    animationDuration: motion["message-enter"].duration,
    animationTimingFunction: motion["message-enter"].timingFunction,
    animationDelay: `${delay}ms`,
    animationFillMode: "both",
  } as const;
}

function asked(n: number) {
  return arriving(GREET_FIRST + GREET_EVERY * n);
}

function heard(n: number) {
  return GREET_FIRST + GREET_EVERY * n + GREET_HEARD;
}

function thinking(n: number) {
  return {
    animationName: passing,
    animationDuration: `${GREET_THINKS + GREET_HEARD}ms`,
    animationDelay: `${heard(n)}ms`,
    animationFillMode: "both",
  } as const;
}

function answered(n: number) {
  return arriving(heard(n) + GREET_THINKS);
}

function talk(n: 0 | 1 | 2) {
  return css.create({
    asked: asked(n),
    heard: arriving(heard(n)),
    thinking: thinking(n),
    answered: answered(n),
    tile: { backgroundColor: TILES[n] },
    breathing: {
      animationName: breathe,
      animationDuration: motion.working.duration,
      animationTimingFunction: motion.working.timingFunction,
      animationIterationCount: "infinite",
    },
  });
}

export const talks = [talk(0), talk(1), talk(2)] as const;

export type Talk = (typeof talks)[number];

export const moving = css.create({
  face: {
    animationName: fadeDown,
    animationDuration: motion.greet.duration,
    animationTimingFunction: motion.greet.timingFunction,
    animationFillMode: "both",
  },
  hello: arriving(140),
  what: arriving(220),
  foot: arriving(300),
  breathing: {
    animationName: breathe,
    animationDuration: motion.working.duration,
    animationTimingFunction: motion.working.timingFunction,
    animationIterationCount: "infinite",
  },
  forward: {
    animationName: slide(spacing.slide),
    animationDuration: motion.step.duration,
    animationTimingFunction: motion.step.timingFunction,
    animationFillMode: "both",
  },
  backward: {
    animationName: slide(-spacing.slide),
    animationDuration: motion.step.duration,
    animationTimingFunction: motion.step.timingFunction,
    animationFillMode: "both",
  },
});
