import { useWide } from "../room";
import { perScheme } from "../perScheme";
import {
  palettes,
  raised,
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
const LAPPED = -(size["quote-lap"] + spacing.sm);
const ROW_SIDE = 10;
const THREE = 3;
const MARK = 16;
const LINE_TALL = 20;
const RADIO_RING = 5;
const RING = 1;
const FITS = -1;
const KNOB = size["switch-tall"] - 2 * spacing.ring;
const CHANNEL_END = spacing.sm - (size["channel-button"] - spacing.md) / 2;
const EMPTY_LINE = 20;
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
  const tall = { lineHeight: typography.body.lineHeight };
  const pill = { paddingHorizontal: ROW_SIDE, paddingVertical: spacing.ring };
  const mark = { width: MARK, height: MARK };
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
    askRow: { gap: spacing.xs },
    askLabel: { ...phone.askLabel, ...tall },
    originText: { ...phone.originText, ...tall },
    originName: { ...phone.originName, ...tall },
    page: { ...phone.page, borderRadius: 0 },
    askNote: { ...phone.askNote, ...tall },
    outputLabel: { ...phone.outputLabel, ...tall },
    cameNote: { ...phone.cameNote, ...tall },
    cameWarn: { ...phone.cameWarn, ...tall },
    pill: { ...phone.pill, ...pill },
    pillText: { ...phone.pillText, ...tall },
    warnPill: { ...phone.warnPill, ...pill },
    warnPillText: { ...phone.warnPillText, ...tall },
    declineButton: { ...phone.declineButton, ...button },
    allowButton: { ...phone.allowButton, ...button },
    quietButton: { ...phone.quietButton, ...button },
    laterButton: {
      ...phone.laterButton,
      ...button,
    },
    laterText: {
      color: palette.muted,
      ...typography.caption,
      ...tall,
      fontWeight: 400,
    },
    raisedCard: {
      ...phone.raisedCard,
      ...card,
      ...rim,
      paddingHorizontal: spacing.xl,
      paddingVertical: spacing.xl,
      boxShadow: raised(),
    },
    formTop: { gap: spacing.ring },
    raisedTitle: { ...phone.raisedTitle, ...typography.title },
    formInput: { ...phone.formInput, borderRadius: rounded.sm },
    loginInput: { ...phone.loginInput, borderRadius: rounded.sm },
    keptFoot: { flexDirection: "row", alignItems: "center", gap: spacing.sm },
    tickRow: { ...phone.tickRow, paddingVertical: 0 },
    tickOn: {
      ...phone.tickOn,
      ...mark,
      borderRadius: spacing.xs,
      backgroundColor: palette.text,
    },
    tickOff: { ...phone.tickOff, ...mark, borderRadius: spacing.xs },
    radioOn: { ...phone.radioOn, ...mark, borderWidth: RADIO_RING },
    radioOff: { ...phone.radioOff, ...mark },
    accounts: {
      ...phone.accounts,
      backgroundColor: palette["warn-soft"],
      gap: TIGHT,
      paddingHorizontal: 0,
      paddingVertical: 0,
    },
    cardLink: { ...phone.cardLink, ...typography.small },
    came: { gap: TIGHT },
    output: { gap: spacing.xs },
    outputBox: { ...phone.outputBox, borderRadius: rounded.md },
    outputBoxed: { ...phone.outputBoxed, borderRadius: rounded.md },
    long: { gap: TIGHT },
    failedMore: {
      paddingTop: spacing.md,
      borderTopWidth: RING,
      borderTopColor: palette.line,
    },
    failedDetail: {
      ...phone.outputBoxed,
      borderRadius: rounded.md,
    },
    job: { ...phone.job, ...card, ...rim },
    jobOpen: { ...phone.jobOpen, gap: ROW_SIDE },
    failed: { ...phone.failed, ...card },
    failedLine: {
      ...phone.failedLine,
      ...turn,
      height: LINE_TALL,
      gap: TIGHT,
      paddingVertical: 0,
    },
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
    outcomeText: { ...phone.outcomeText, ...typography.body },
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
    assistantSide: { ...phone.assistantSide, gap: spacing.sm },
    sentFiles: { ...phone.sentFiles, marginBottom: 0 },
    sentAway: { ...phone.sentAway, borderRadius: rounded.sm },
    sentLarge: { ...phone.sentLarge, borderRadius: rounded.sm },
    sentRoom: {
      ...phone.sentRoom,
      borderRadius: rounded.sm,
      boxShadow: soft(scheme, 0.4),
    },
    sentPicture: { ...phone.sentPicture, borderRadius: rounded.sm },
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
    quotedLapped: {
      paddingBottom: size["quote-lap"] + spacing.sm,
      marginBottom: LAPPED,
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
    emptyTitle: { ...phone.emptyTitle, lineHeight: EMPTY_LINE },
    emptyHint: { ...phone.emptyHint, ...typography.small },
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
      backgroundColor: palette.canvas,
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
      paddingBottom: spacing.md,
    },
    topicModalField: { ...phone.topicModalField, paddingBottom: spacing.lg },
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

const desks = perScheme(desk);

export function useSheet(): Sheet {
  const scheme = useScheme();
  return (useWide() ? desks : sheets)[scheme];
}
