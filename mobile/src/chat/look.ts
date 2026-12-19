import { isLiquidGlassAvailable } from "expo-glass-effect";
import { Platform, StyleSheet } from "react-native";
import { css } from "react-native-reanimated";
import { moves } from "../character/look";
import {
  inkOn,
  motion,
  palettes,
  soft,
  rounded,
  size,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const GLASS = isLiquidGlassAvailable();

export const INPUT_ROWS = Platform.select({ web: 1 });

export const ICON = 20;
export const ICON_SMALL = 14;
export const TICK = 18;
export const PAGE_RATIO = 16 / 10;
export const BUTTON = 36;
export const PULL_TO_REPLY = 64;
export const MENU_WIDTH = 220;
export const MENU_ROW = 44;
export const ASK_BUTTON = 44;
export const AWAY_FROM_LATEST = 240;
export const FOLLOW_SLACK = 48;

const fadeIn = css.keyframes({ from: { opacity: 0 }, to: { opacity: 1 } });

const grow = css.keyframes({
  from: { transform: [{ scale: 1 }] },
  to: { transform: [{ scale: 1.04 }] },
});

const breathe = css.keyframes({
  "0%": { opacity: 1 },
  "50%": { opacity: 0.45 },
  "100%": { opacity: 1 },
});

const slideIn = css.keyframes({
  from: { transform: [{ translateX: -size.drawer }] },
  to: { transform: [{ translateX: 0 }] },
});

const rise = css.keyframes({
  from: { opacity: 0, transform: [{ scale: 0.92 }] },
  to: { opacity: 1, transform: [{ scale: 1 }] },
});

export const moving = css.create({
  entering: {
    animationName: fadeIn,
    animationDuration: motion["message-enter"].duration,
    animationTimingFunction: motion["message-enter"].timingFunction,
    animationFillMode: "both",
  },
  breathing: {
    animationName: breathe,
    animationDuration: motion.working.duration,
    animationTimingFunction: motion.working.timingFunction,
    animationIterationCount: "infinite",
  },
  drawer: {
    animationName: slideIn,
    animationDuration: motion.step.duration,
    animationTimingFunction: motion.step.timingFunction,
    animationFillMode: "both",
  },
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
  const rim =
    scheme === "dark" ? { borderTopWidth: 1, borderTopColor: palette.rim } : {};
  const bubble = {
    borderRadius: rounded.xl,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
  };
  const card = {
    gap: spacing.md,
    marginVertical: spacing.md,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
    borderRadius: rounded.xl,
    boxShadow: soft(scheme, 1),
  } as const;
  const answer = {
    flex: 1,
    height: ASK_BUTTON,
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.lg,
  } as const;
  const pill = {
    paddingHorizontal: spacing.sm,
    paddingVertical: spacing.rise,
    borderRadius: rounded.full,
  } as const;
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    ask: { ...card, backgroundColor: palette.surface },
    askOpen: { ...card, backgroundColor: palette["warn-soft"] },
    askTitle: { color: palette.text, ...typography.body, fontWeight: 600 },
    askRow: { gap: spacing.rise },
    askLabel: { color: palette.muted, ...typography.caption },
    askValue: { color: palette.text, ...typography.body },
    askCode: { color: palette.text, ...typography.code },
    askNote: { color: palette.muted, ...typography.caption },
    askButtons: { flexDirection: "row", gap: spacing.sm },
    declineButton: { ...answer, backgroundColor: palette.surface },
    declineText: { color: palette.text, ...typography.body, fontWeight: 500 },
    allowButton: { ...answer, backgroundColor: palette.text },
    allowText: {
      color: inkOn(palette, palette.text),
      ...typography.body,
      fontWeight: 600,
    },
    failed: { ...card, backgroundColor: palette["danger-soft"] },
    failedHead: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
    failedFoot: {
      flexDirection: "row",
      alignItems: "center",
      justifyContent: "space-between",
      gap: spacing.sm,
    },
    retryButton: {
      height: ASK_BUTTON,
      justifyContent: "center",
      paddingHorizontal: spacing.xl,
      borderRadius: rounded.lg,
      backgroundColor: palette.text,
    },
    details: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.xs,
      paddingVertical: spacing.sm,
    },
    failedDetail: {
      color: palette.text,
      ...typography.code,
      padding: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
    },
    failedLine: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingVertical: spacing.sm,
    },
    failedLineText: {
      color: palette.danger,
      ...typography.caption,
      fontWeight: 500,
    },
    came: { gap: spacing.sm },
    cameNote: { color: palette.muted, ...typography.caption, fontWeight: 500 },
    cameWarn: { color: palette.warn, ...typography.caption, fontWeight: 500 },
    cameFailed: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.xs,
    },
    output: { gap: spacing.rise },
    outputLabel: { color: palette.muted, ...typography.caption },
    outputBox: { borderRadius: rounded.lg, backgroundColor: palette.canvas },
    outputPage: {
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
    },
    outputText: { color: palette.text, ...typography.code },
    pillRow: { flexDirection: "row" },
    cardHost: { color: palette.muted, ...typography.caption },
    loginInput: {
      color: palette.text,
      ...typography.body,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette.surface,
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    tickRow: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingVertical: spacing.xs,
    },
    tickOn: {
      width: TICK,
      height: TICK,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.sm,
      backgroundColor: palette.primary,
    },
    tickOff: {
      width: TICK,
      height: TICK,
      borderRadius: rounded.sm,
      backgroundColor: palette.bubble,
    },
    radioOn: {
      width: TICK,
      height: TICK,
      borderRadius: rounded.full,
      borderWidth: spacing.xs,
      borderColor: palette.primary,
      backgroundColor: palette.surface,
    },
    radioOff: {
      width: TICK,
      height: TICK,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    tickText: { flex: 1, color: palette.text, ...typography.small },
    tickNote: { flex: 1, color: palette.muted, ...typography.caption },
    cardLinks: { flexDirection: "row", flexWrap: "wrap", gap: spacing.md },
    cardLink: {
      color: palette.muted,
      ...typography.caption,
      textDecorationLine: "underline",
    },
    accounts: {
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette.surface,
    },
    wrong: {
      color: palette.danger,
      ...typography.caption,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette["danger-soft"],
    },
    page: {
      width: "100%",
      aspectRatio: PAGE_RATIO,
      borderRadius: rounded.lg,
      overflow: "hidden",
      backgroundColor: palette.surface,
    },
    pageImage: { width: "100%", height: "100%" },
    formTitle: {
      flex: 1,
      color: palette.text,
      ...typography.body,
      fontWeight: 600,
    },
    formInput: {
      color: palette.text,
      ...typography.body,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    outcome: {
      ...rim,
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      marginVertical: spacing.sm,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.xl,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 0.6),
    },
    outcomeText: { flex: 1, color: palette.text, ...typography.small },
    sentFiles: {
      flexDirection: "row",
      flexWrap: "wrap",
      justifyContent: "flex-end",
      gap: spacing.sm,
    },
    sentPicture: {
      width: size.picture,
      height: size.picture,
      borderRadius: rounded.lg,
    },
    sentFile: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      maxWidth: "100%",
      height: size.picture,
      paddingHorizontal: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette.bubble,
    },
    sentFileSaid: { flexShrink: 1 },
    sentFileName: { color: palette.text, ...typography.small },
    sentFileKind: { color: palette.muted, ...typography.caption },
    noBubble: {},
    pill: { ...pill, backgroundColor: palette.canvas },
    pillText: { color: palette.muted, ...typography.caption, fontWeight: 500 },
    warnPill: { ...pill, backgroundColor: palette["warn-soft"] },
    warnPillText: {
      color: palette.warn,
      ...typography.caption,
      fontWeight: 500,
    },
    lineArea: { flex: 1, justifyContent: "flex-end" },
    lineList: { flexGrow: 0, flexShrink: 1 },
    lines: { paddingHorizontal: spacing.lg, paddingVertical: spacing.md },
    ownerRow: {
      flexDirection: "row",
      justifyContent: "flex-end",
      paddingVertical: spacing.md,
    },
    traffic: {
      alignSelf: "flex-start",
      maxWidth: "85%",
      alignItems: "flex-start",
      gap: spacing.xs,
      paddingVertical: spacing.md,
    },
    trafficMine: {
      alignSelf: "flex-end",
      maxWidth: "80%",
      alignItems: "flex-end",
      gap: spacing.xs,
      paddingVertical: spacing.md,
    },
    trafficHead: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.xs,
      flexShrink: 1,
    },
    trafficText: { color: palette.muted, ...typography.caption, flexShrink: 1 },
    trafficName: {
      color: palette.muted,
      ...typography.caption,
      fontWeight: 600,
    },
    ownerSide: { maxWidth: "80%", alignItems: "flex-end", gap: spacing.xs },
    assistantSide: { maxWidth: "85%", alignItems: "flex-start" },
    assistantRow: {
      flexDirection: "row",
      justifyContent: "flex-start",
      paddingVertical: spacing.md,
    },
    day: {
      alignItems: "center",
      paddingTop: spacing.md,
      paddingBottom: spacing.sm,
    },
    dayText: { color: palette.muted, ...typography.caption, fontWeight: 500 },
    head: { alignItems: "center", paddingTop: spacing.xs },
    menuButton: {
      position: "absolute",
      left: spacing.md,
      top: spacing.xs,
      width: BUTTON,
      height: BUTTON,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.full,
    },
    sheet: {
      position: "absolute",
      left: 0,
      top: 0,
      bottom: 0,
      width: size.drawer,
      paddingHorizontal: spacing.lg,
      borderTopRightRadius: rounded.xl,
      borderBottomRightRadius: rounded.xl,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 2),
    },
    sheetBody: { gap: spacing.slide, paddingTop: spacing.group },
    sideSection: { gap: spacing.sm },
    sideHead: { flexDirection: "row", alignItems: "center", gap: spacing.xs },
    sideHeadText: {
      color: palette.muted,
      ...typography.small,
      fontWeight: 600,
    },
    sideRow: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
    },
    sideMain: { flex: 1 },
    sideText: { color: palette.text, ...typography.body, fontWeight: 500 },
    sideQuiet: { color: palette.muted, ...typography.small },
    sideTime: { flexDirection: "row", alignItems: "baseline", gap: spacing.xs },
    sideTimeFace: { color: palette.text, ...typography.body, fontWeight: 600 },
    name: {
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    nameText: { color: palette.text, ...typography.small, fontWeight: 600 },
    ownerBubble: { ...bubble, backgroundColor: palette.primary },
    assistantBubble: {
      ...bubble,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
    },
    replyMark: {
      position: "absolute",
      right: 0,
      top: 0,
      bottom: 0,
      justifyContent: "center",
    },
    lineText: { color: palette.text, ...typography.body },
    ownerText: { color: inkOn(palette, palette.primary), ...typography.body },
    quoted: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.xl,
      backgroundColor: palette.bubble,
    },
    quoteSaid: { flexShrink: 1 },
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
      backgroundColor: palette.raised,
      paddingHorizontal: spacing.md,
      paddingTop: spacing.xs,
      paddingBottom: spacing.sm,
    },
    composer: {
      ...rim,
      borderRadius: rounded.composer,
      boxShadow: soft(scheme, 1.6),
      paddingLeft: spacing.xs,
      paddingRight: spacing.xs,
      paddingVertical: spacing.xs,
      gap: spacing.xs,
    },
    solid: { backgroundColor: palette.surface },
    waiting: { opacity: 0.5 },
    replying: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      marginTop: spacing.xs,
      paddingLeft: spacing.md,
      paddingVertical: spacing.xs,
      borderRadius: rounded.group,
      backgroundColor: palette.bubble,
    },
    replyingSaid: {
      flex: 1,
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
    },
    typing: { flexDirection: "row", alignItems: "center", gap: spacing.xs },
    drafts: { gap: spacing.xs, paddingTop: spacing.xs },
    draft: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingLeft: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette.bubble,
    },
    draftPicture: {
      width: BUTTON,
      height: BUTTON,
      marginVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    draftName: { flex: 1, color: palette.text, ...typography.small },
    takeOff: {
      width: BUTTON,
      height: BUTTON,
      alignItems: "center",
      justifyContent: "center",
    },
    composerNote: {
      color: palette.muted,
      ...typography.caption,
      paddingTop: spacing.xs,
    },
    pickTray: { flexDirection: "row", gap: spacing.sm, paddingTop: spacing.xs },
    pickButton: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      height: BUTTON,
      borderRadius: rounded.full,
      backgroundColor: palette.bubble,
    },
    pickText: { color: palette.text, ...typography.body },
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
      backgroundColor: palette.text,
    },
    sendOff: {
      width: BUTTON,
      height: BUTTON,
      borderRadius: rounded.full,
      alignItems: "center",
      justifyContent: "center",
      backgroundColor: palette.bubble,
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
    menuPlace: { position: "absolute" },
    menu: {
      width: MENU_WIDTH,
      paddingVertical: spacing.xs,
      ...rim,
      borderRadius: rounded.lg,
      boxShadow: soft(scheme, 1),
    },
    solidMenu: { backgroundColor: palette.raised },
    menuItem: {
      height: MENU_ROW,
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
    },
    menuText: { color: palette.text, ...typography.body },
    rich: { gap: spacing.xs, flexShrink: 1 },
    thinking: {
      alignSelf: "flex-start",
      marginTop: spacing.xs,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.xl,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
    },
    dots: { flexDirection: "row", gap: spacing.xs },
    dot: {
      width: spacing.rise,
      height: spacing.rise,
      borderRadius: rounded.full,
      backgroundColor: palette.muted,
    },
    richGap: { height: spacing.rise },
    heading: {
      color: palette.text,
      ...typography.title,
      paddingTop: spacing.ring,
    },
    item: { flexDirection: "row", gap: spacing.sm },
    itemIn: { flexDirection: "row", gap: spacing.sm, paddingLeft: spacing.lg },
    itemDeep: {
      flexDirection: "row",
      gap: spacing.sm,
      paddingLeft: spacing.group,
    },
    mark: {
      minWidth: spacing.md,
      color: palette.primary,
      ...typography.body,
      fontWeight: 600,
    },
    itemText: { flexShrink: 1, color: palette.text, ...typography.body },
    bold: { fontWeight: 700 },
    inlineCode: {
      fontFamily: typography.code.fontFamily,
      fontSize: typography.code.fontSize,
      backgroundColor: palette.bubble,
      borderRadius: rounded.sm,
    },
    codeBlock: {
      marginVertical: spacing.ring,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
      borderRadius: rounded.lg,
      backgroundColor: palette.bubble,
    },
    codeText: { color: palette.text, ...typography.code },
    tableRow: {
      flexDirection: "row",
      gap: spacing.xl,
      paddingVertical: spacing.sm,
    },
    tableRowUnder: {
      flexDirection: "row",
      gap: spacing.xl,
      paddingVertical: spacing.sm,
      borderTopWidth: 1,
      borderTopColor: palette.line,
    },
    cell: {
      flexGrow: 1,
      flexShrink: 1,
      color: palette.text,
      ...typography.body,
    },
    cellCenter: {
      flexGrow: 1,
      flexShrink: 1,
      color: palette.text,
      ...typography.body,
      textAlign: "center",
    },
    cellEnd: {
      flexGrow: 1,
      flexShrink: 1,
      color: palette.text,
      ...typography.body,
      textAlign: "right",
    },
  });
}

export type Sheet = ReturnType<typeof sheet>;

export const sheets = { light: sheet("light"), dark: sheet("dark") };

export const HEAD = size.picture;

export const head = moves(HEAD);
