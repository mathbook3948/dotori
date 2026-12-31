import { useWide } from "../room";
import {
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  useScheme,
  type Scheme,
} from "../theme";
import { sheets, type Sheet } from "./look";

const TIGHT = spacing.rise;
const BUBBLE_SIDE = 14;
const ROW_SIDE = 10;
const THREE = 3;
const RING = 1;
const FITS = -1;
const KNOB = size["switch-tall"] - 2 * spacing.ring;
const CHANNEL_END = spacing.sm - (size["channel-button"] - spacing.md) / 2;
const BUTTON_TALL = typography.body.lineHeight + 2 * TIGHT;

function desk(scheme: Scheme): Sheet {
  const palette = palettes[scheme];
  const phone = sheets[scheme];
  const rim = { borderTopWidth: RING, borderTopColor: palette.rim } as const;
  const bare = { backgroundColor: palette.canvas, boxShadow: [] };
  const turn = { marginVertical: 0, marginBottom: spacing.turn };
  const card = { ...turn, borderRadius: rounded.lg };
  const button = {
    flex: FITS,
    height: BUTTON_TALL,
    paddingHorizontal: spacing.lg,
    borderRadius: rounded.sm,
  };
  const dialogButton = { ...button, minHeight: BUTTON_TALL };
  const round = { width: size.send, height: size.send };
  const channelButton = {
    width: size["channel-button"],
    height: size["channel-button"],
    borderRadius: rounded.sm,
  };
  const channel = {
    minHeight: size.channel,
    height: size.channel,
    gap: TIGHT,
    marginHorizontal: 0,
    paddingLeft: spacing.sm,
    paddingRight: CHANNEL_END,
    paddingVertical: 0,
    borderRadius: rounded.md,
  };
  const rows = { gap: THREE };
  return {
    ...phone,
    ask: { ...phone.ask, ...card },
    askOpen: { ...phone.askOpen, ...card },
    askButtons: { ...phone.askButtons, justifyContent: "flex-end" },
    declineButton: { ...phone.declineButton, ...button },
    allowButton: { ...phone.allowButton, ...button },
    job: { ...phone.job, ...card, ...rim },
    jobOpen: { ...phone.jobOpen, gap: ROW_SIDE },
    failed: { ...phone.failed, ...card },
    failedLine: { ...phone.failedLine, ...turn, paddingVertical: 0 },
    retryButton: {
      ...phone.retryButton,
      height: BUTTON_TALL,
      paddingHorizontal: spacing.lg,
      borderRadius: rounded.sm,
    },
    outcome: {
      ...phone.outcome,
      ...card,
      gap: ROW_SIDE,
      paddingVertical: ROW_SIDE,
    },
    linesWide: {
      ...phone.linesWide,
      paddingHorizontal: size.edge,
      paddingTop: spacing.turn,
      paddingBottom: spacing.xs,
    },
    talk: { ...phone.talk, justifyContent: "flex-start" },
    day: { ...phone.day, paddingTop: 0, paddingBottom: spacing.turn },
    ownerRow: {
      ...phone.ownerRow,
      paddingVertical: 0,
      paddingBottom: spacing.turn,
    },
    assistantRow: {
      ...phone.assistantRow,
      paddingVertical: 0,
      paddingBottom: spacing.turn,
    },
    ownerSide: { ...phone.ownerSide, gap: spacing.sm },
    ownerBubble: { ...phone.ownerBubble, paddingHorizontal: BUBBLE_SIDE },
    assistantBubble: {
      ...phone.assistantBubble,
      paddingHorizontal: spacing.lg,
      paddingVertical: ROW_SIDE,
      boxShadow: soft(scheme, 0.4),
    },
    thinking: {
      ...phone.thinking,
      paddingVertical: spacing.sm + TIGHT,
      boxShadow: soft(scheme, 0.4),
    },
    quoted: {
      ...phone.quoted,
      paddingVertical: TIGHT,
    },
    rich: { ...phone.rich, ...rows },
    tableRow: { ...phone.tableRow, gap: spacing.xl + spacing.xs },
    tableRowUnder: { ...phone.tableRowUnder, gap: spacing.xl + spacing.xs },
    head: { ...phone.head, paddingTop: spacing.sm, gap: 0 },
    plate: {
      ...phone.plate,
      ...bare,
      width: size.picture,
      height: size.picture - spacing.xs,
      justifyContent: "flex-start",
    },
    name: {
      ...phone.name,
      backgroundColor: palette.bubble,
      boxShadow: [],
    },
    menuSpot: {
      ...phone.menuSpot,
      top: spacing.sm,
      left: spacing.sm,
      flexDirection: "row",
      gap: spacing.sm,
    },
    waitingPill: { ...phone.waitingPill, ...rim, height: size.send },
    toLatestButton: { ...phone.toLatestButton, ...rim, ...round },
    composerAreaWide: {
      ...phone.composerAreaWide,
      paddingHorizontal: spacing.lg + RING,
      paddingTop: spacing.sm + RING,
      paddingBottom: size.status + RING,
    },
    composer: {
      ...phone.composer,
      ...rim,
      padding: TIGHT,
      borderRadius: rounded.composer - RING,
    },
    composerInside: { ...phone.composerInside, gap: spacing.sm },
    typing: { ...phone.typing, alignItems: "flex-end", gap: spacing.sm },
    pickTray: {
      ...phone.pickTray,
      ...round,
      alignItems: "center",
      justifyContent: "center",
      paddingTop: 0,
    },
    iconButton: {
      ...phone.iconButton,
      width: size.button,
      height: size.button,
      borderRadius: rounded.sm,
    },
    replying: {
      ...phone.replying,
      marginTop: 0,
      paddingLeft: spacing.sm,
      paddingRight: spacing.ring,
      borderRadius: rounded.composer - RING - TIGHT,
    },
    drafts: {
      ...phone.drafts,
      flexDirection: "row",
      flexWrap: "wrap",
      gap: spacing.sm,
      padding: spacing.xs,
    },
    input: { ...phone.input, paddingVertical: TIGHT },
    send: { ...phone.send, ...round },
    sendOff: { ...phone.sendOff, ...round },
    routineMark: {
      ...phone.routineMark,
      width: size.mark,
      height: size.mark,
      borderRadius: rounded.lg,
    },
    toggle: {
      ...phone.toggle,
      width: size.switch,
      height: size["switch-tall"],
    },
    toggleKnob: { ...phone.toggleKnob, width: KNOB, height: KNOB },
    menu: {
      ...phone.menu,
      ...rim,
      width: size.menu,
      padding: spacing.xs,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    menuItem: {
      ...phone.menuItem,
      height: size["menu-row"],
      gap: spacing.sm,
      paddingHorizontal: ROW_SIDE,
      borderRadius: rounded.sm,
    },
    places: {
      ...phone.places,
      borderTopRightRadius: rounded.xl,
      borderBottomRightRadius: rounded.xl,
    },
    placesBody: { ...phone.placesBody, paddingTop: 0, gap: 0 },
    topicPlace: { paddingBottom: spacing.ring },
    topicHead: {
      ...phone.topicHead,
      marginBottom: spacing.ring,
      gap: TIGHT,
      paddingLeft: spacing.sm,
      paddingRight: CHANNEL_END,
    },
    topicHeadText: {
      ...phone.topicHeadText,
      ...typography.caption,
      color: palette.muted,
      fontWeight: 500,
    },
    topicAddIcon: { ...phone.topicAddIcon, ...channelButton },
    topicRow: { ...phone.topicRow, ...channel },
    topicRowActive: { ...phone.topicRowActive, ...channel },
    topicRowLifted: {
      ...phone.topicRowLifted,
      backgroundColor: palette.bubble,
    },
    topicRowMain: { ...phone.topicRowMain, gap: TIGHT, paddingVertical: 0 },
    topicRowText: { ...phone.topicRowText, ...typography.small },
    topicRowMark: { ...phone.topicRowMark, width: size["channel-button"] },
    topicRowDot: {
      ...phone.topicRowDot,
      width: spacing.xs,
      height: spacing.xs,
    },
    topicMoreButton: { ...phone.topicMoreButton, ...channelButton },
    topicDivider: {
      ...phone.topicDivider,
      marginVertical: spacing.xs,
      marginHorizontal: spacing.sm,
    },
    topicModalHead: {
      ...phone.topicModalHead,
      paddingTop: 0,
      paddingBottom: spacing.sm,
    },
    topicModalField: { ...phone.topicModalField, paddingBottom: spacing.xl },
    topicAddInput: {
      ...phone.topicAddInput,
      paddingVertical: spacing.sm,
      borderRadius: rounded.md,
    },
    topicModalButtonsWide: {
      ...phone.topicModalButtonsWide,
      justifyContent: "flex-end",
      paddingBottom: spacing.xl,
    },
    topicModalCancel: { ...phone.topicModalCancel, ...dialogButton },
    topicModalSubmit: { ...phone.topicModalSubmit, ...dialogButton },
    topicAddButtonOff: { ...phone.topicAddButtonOff, ...dialogButton },
  };
}

export function deskMenu(rows: number) {
  return {
    width: size.menu,
    height: rows * size["menu-row"] + 2 * spacing.xs + RING,
  };
}

const desks = { light: desk("light"), dark: desk("dark") };

export function useSheet(): Sheet {
  const scheme = useScheme();
  return (useWide() ? desks : sheets)[scheme];
}
