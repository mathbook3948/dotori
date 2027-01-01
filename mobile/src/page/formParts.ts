import {
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const MENU_ROW = 38;
export const MENU_EDGE = spacing.xs;
export const MENU_TOLD = 56;
export const MENU_WIDE = 320;
export const MENU_ROWS = 8;
export const NAV_ICON = 17;
export const FIELD_ICON = 14;
export const CHECK_ICON = 13;
export const BADGE_ICON = 11;
export const ADD_ICON = 13;
export const CHIP_ICON = 17;

export const MARK_ICON = size.mark / 2;
export const MARK_ADD = Math.round(size.mark * 0.44);

export const DESK_CHART = 132;

const STRIP = 38;
const PICTURE = 18;
const LETTER = 15;
const ROW_GAP = 10;
const SPAN = 160;
const COUNT = 20;
const COUNT_LINE = 28;
const BAR_GAP = 3;
const PANE_EDGE = 40;
const BADGE = 24;
const BADGE_OUT = 5;
const FACE_TOP = 24;
const NAME = 24;
const LINE = typography.body.lineHeight;
const FIELD_ROW = LINE + 2 * spacing.sm;
const THEME_TALL = 52;
export const THEME_GAP = 10;
const THEME_ROUND = 10;
const THEME_BAR = 4;
const LINE_BAR = "70%";
const PRIMARY_BAR = "45%";
const TRACK_ROUND = 11;
export const TRACK_ROOM = 3;
const TILE = size.swatch + 3 * 2 * spacing.ring;
const PRESETS = 5;
const ACCOUNT_ROUND = 12;
const INVITE_GAP = 20;
const RADIO = 14;
const RADIO_TOP = 3.5;
const READING = 12;
const LINE_EDGE = 1;
const STEP = 18;
const STEP_TEXT = 11;
const STEP_TOP = 1.5;

function share(of: `${number}%`) {
  return { flexGrow: 0, flexShrink: 0, flexBasis: of, minWidth: 0 } as const;
}

export function formParts(scheme: Scheme) {
  const palette = palettes[scheme];
  const middle = { flexDirection: "row", alignItems: "center" } as const;
  const fine = { ...typography.caption, lineHeight: LINE } as const;
  const field = {
    ...middle,
    gap: spacing.sm,
    minWidth: 0,
    minHeight: FIELD_ROW,
    paddingHorizontal: spacing.md,
    borderRadius: rounded.field,
    backgroundColor: palette.canvas,
  } as const;
  const formLine = {
    flexDirection: "row",
    minHeight: FIELD_ROW,
    gap: spacing.xl,
  } as const;
  const formLabel = {
    flexGrow: 0,
    flexShrink: 0,
    width: size.label,
    color: palette.text,
    ...typography.body,
    fontWeight: 500,
  } as const;
  const formName = {
    color: palette.text,
    ...typography.title,
    lineHeight: LINE,
  } as const;
  const emptySaid = {
    color: palette.muted,
    ...typography.body,
    textAlign: "center",
  } as const;
  const formButtons = {
    ...middle,
    justifyContent: "flex-end",
    gap: spacing.md,
  } as const;
  const menuRow = {
    ...middle,
    gap: spacing.sm,
    height: MENU_ROW,
    paddingHorizontal: spacing.md,
    borderRadius: rounded.md,
  } as const;
  const pickTold = { ...menuRow, gap: ROW_GAP, height: MENU_TOLD } as const;
  const account = {
    ...middle,
    gap: spacing.md,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.sm,
    borderWidth: 1,
    borderColor: palette.line,
    borderRadius: ACCOUNT_ROUND,
  } as const;
  const inviteWay = {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: spacing.md,
    paddingHorizontal: spacing.md,
    paddingVertical: ROW_GAP,
    borderRadius: rounded.lg,
  } as const;
  const noted = {
    ...fine,
    paddingHorizontal: spacing.md,
    paddingVertical: spacing.rise,
    borderRadius: rounded.lg,
    overflow: "hidden",
  } as const;
  const themePicture = {
    flexDirection: "row",
    height: THEME_TALL,
    padding: spacing.ring,
    borderRadius: THEME_ROUND,
    backgroundColor: palette.line,
  } as const;
  const themeHalf = {
    flex: 1,
    justifyContent: "flex-end",
    gap: spacing.xs,
    padding: spacing.rise,
  } as const;
  const themeBar = { height: THEME_BAR, borderRadius: rounded.full } as const;
  const round = { borderRadius: rounded.full } as const;
  return {
    deskRoom: {
      flex: 1,
      alignItems: "center",
      paddingTop: STRIP,
      paddingBottom: spacing.xl,
      backgroundColor: palette.canvas,
    },
    deskInside: {
      flex: 1,
      flexDirection: "row",
      width: "100%",
      maxWidth: size.settings,
    },
    deskNav: { flexGrow: 0, width: size.sidebar },
    deskNavInside: {
      gap: spacing.ring,
      paddingHorizontal: spacing.md,
      paddingTop: spacing.xs,
      paddingBottom: spacing.lg,
    },
    deskBack: { paddingBottom: spacing.sm },
    deskShelf: {
      color: palette.muted,
      ...typography.caption,
      paddingHorizontal: spacing.md,
      paddingTop: spacing.md,
      paddingBottom: spacing.xs,
    },
    deskSeam: {
      height: 1,
      margin: spacing.md,
      backgroundColor: palette.line,
    },
    deskPanel: {
      flex: 1,
      minWidth: 0,
      marginRight: spacing.xl,
      borderRadius: rounded.xl,
      backgroundColor: palette.surface,
      overflow: "hidden",
    },
    deskHead: {
      width: "100%",
      maxWidth: size.page + 2 * PANE_EDGE,
      alignSelf: "center",
    },
    deskBody: {
      width: "100%",
      maxWidth: size.page + 2 * PANE_EDGE,
      alignSelf: "center",
      gap: spacing.group,
      paddingHorizontal: PANE_EDGE,
      paddingTop: spacing.xl,
      paddingBottom: PANE_EDGE,
    },
    formGroup: { gap: spacing.md },
    emptyPart: {
      alignItems: "center",
      gap: spacing.sm,
      paddingHorizontal: spacing.turn,
      paddingTop: spacing.group * 2,
    },
    emptyTitle: emptySaid,
    emptyHint: emptySaid,
    formNames: { gap: spacing.ring },
    formName,
    formCard: {
      padding: spacing.xl,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.lg,
      backgroundColor: palette.raised,
    },
    formRows: { gap: spacing.lg },
    formSeam: {
      height: 1,
      marginVertical: spacing.lg,
      backgroundColor: palette.line,
    },
    formRow: { gap: spacing.rise },
    formLine: { ...formLine, paddingVertical: LINE_EDGE },
    formLineTiles: { ...formLine, minHeight: 0 },
    formLineBeside: { ...formLine, alignItems: "center" },
    formLineTrack: {
      flexDirection: "row",
      flexWrap: "wrap",
      alignItems: "center",
      alignContent: "center",
      justifyContent: "space-between",
      minHeight: FIELD_ROW,
      columnGap: spacing.xl,
      rowGap: spacing.sm,
    },
    formLabel,
    formLabelField: { ...formLabel, paddingTop: spacing.sm },
    formField: { flex: 1, minWidth: 0 },
    formRoomy: { flexGrow: 1, flexShrink: 1, minWidth: 0, maxWidth: "100%" },
    formTrack: { minWidth: 0, maxWidth: "100%" },
    formEnd: { flex: 1, minWidth: 0, alignItems: "flex-end" },
    formNote: { color: palette.muted, ...fine },
    formAlarm: { color: palette.danger, ...fine },
    formShown: { color: palette.muted, ...typography.body },
    formShownField: {
      color: palette.muted,
      ...typography.body,
      paddingVertical: spacing.sm,
    },
    formLink: {
      color: palette.link,
      ...typography.body,
      textDecorationLine: "underline",
    },
    formChip: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.md,
      backgroundColor: palette.canvas,
    },
    formChipSaid: { flex: 1, minWidth: 0 },
    formChipName: {
      color: palette.text,
      ...typography.body,
      fontWeight: "500",
    },
    formPageLink: { color: palette.link, textDecorationLine: "underline" },
    formHead: { ...middle, gap: spacing.md },
    formHeadName: formName,
    formHeadSaid: { flex: 1, minWidth: 0, gap: spacing.xs },
    formSteps: {
      gap: spacing.sm,
      padding: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
    },
    formStep: { flexDirection: "row", gap: spacing.sm },
    formStepNumber: {
      ...round,
      width: STEP,
      height: STEP,
      marginTop: STEP_TOP,
      alignItems: "center",
      justifyContent: "center",
      backgroundColor: palette.selection,
    },
    formStepNumberText: {
      color: palette.text,
      ...typography.caption,
      fontSize: STEP_TEXT,
      lineHeight: STEP,
      fontWeight: 600,
    },
    formSmallLink: {
      color: palette.link,
      ...typography.caption,
      lineHeight: typography.small.lineHeight,
      textDecorationLine: "underline",
    },
    field,
    fieldOpen: { boxShadow: `0 0 0 1px ${palette.primary}` },
    fieldPicker: { width: size.picker, maxWidth: "100%" },
    fieldInput: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
      padding: 0,
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    fieldText: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
    },
    fieldTextBlank: {
      flex: 1,
      minWidth: 0,
      color: palette.muted,
      ...typography.body,
    },
    fieldTall: {
      minHeight: size["field-tall"],
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.rise,
      borderRadius: rounded.field,
      backgroundColor: palette.canvas,
    },
    fieldTallGrows: {
      ...typography.small,
      lineHeight: LINE,
      opacity: 0,
    },
    fieldTallInput: {
      position: "absolute",
      inset: 0,
      color: palette.text,
      ...typography.small,
      lineHeight: LINE,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.rise,
      outlineStyle: "solid",
      outlineWidth: 0,
      overflow: "hidden",
    },
    pickMenu: {
      position: "absolute",
      borderRadius: rounded.field,
      backgroundColor: palette.canvas,
      boxShadow: soft(scheme, 1),
      overflow: "hidden",
    },
    pickSearch: {
      ...middle,
      gap: spacing.sm,
      height: MENU_ROW + 1,
      paddingHorizontal: spacing.lg,
      borderBottomWidth: 1,
      borderBottomColor: palette.line,
    },
    pickList: { padding: MENU_EDGE },
    pickRow: menuRow,
    pickRowOn: { ...menuRow, backgroundColor: palette.bubble },
    pickTold,
    pickToldOn: { ...pickTold, backgroundColor: palette.bubble },
    pickLabel: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
    },
    pickLabelOn: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
      fontWeight: 600,
    },
    pickMark: { width: CHECK_ICON },
    track: {
      flexDirection: "row",
      padding: TRACK_ROOM,
      borderRadius: TRACK_ROUND,
      backgroundColor: palette.bubble,
    },
    trackThumb: {
      position: "absolute",
      top: TRACK_ROOM,
      bottom: TRACK_ROOM,
      borderRadius: rounded.md,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 0.4),
    },
    choice: {
      alignItems: "center",
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    segmentText: {
      color: palette.muted,
      ...typography.small,
      lineHeight: LINE,
    },
    segmentTextOn: {
      color: palette.text,
      ...typography.small,
      lineHeight: LINE,
      fontWeight: 600,
    },
    themes: { flexDirection: "row", gap: THEME_GAP },
    themeTile: { flex: 1, minWidth: 0, gap: spacing.rise },
    themePicture,
    themePictureOn: { ...themePicture, backgroundColor: palette.primary },
    themeLight: {
      ...themeHalf,
      borderTopLeftRadius: THEME_ROUND - spacing.ring,
      borderBottomLeftRadius: THEME_ROUND - spacing.ring,
    },
    themeDark: {
      ...themeHalf,
      borderTopRightRadius: THEME_ROUND - spacing.ring,
      borderBottomRightRadius: THEME_ROUND - spacing.ring,
    },
    themeLine: { ...themeBar, width: LINE_BAR },
    themePrimary: { ...themeBar, width: PRIMARY_BAR },
    themeName: { color: palette.muted, ...fine },
    themeNameOn: { color: palette.text, ...fine, fontWeight: 600 },
    deskFace: {
      alignItems: "center",
      gap: spacing.xs,
      paddingTop: FACE_TOP,
    },
    deskName: {
      color: palette.text,
      ...typography.heading,
      fontSize: NAME,
      lineHeight: LINE,
      paddingTop: spacing.sm,
    },
    deskVersion: { color: palette.muted, ...typography.body },
    tableHalf: { ...middle, ...share("50%"), gap: spacing.md },
    tableForty: { ...middle, ...share("40%"), gap: spacing.md },
    tableMost: { ...middle, ...share("45%"), gap: spacing.md },
    tableCount: share("15%"),
    invite: {
      flexDirection: "row",
      flexWrap: "wrap",
      alignItems: "flex-start",
      gap: INVITE_GAP,
      padding: spacing.lg,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
    },
    inviteTile: {
      width: size.qr,
      height: size.qr,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.md,
      backgroundColor: scheme === "dark" ? palette.text : palette.canvas,
      overflow: "hidden",
    },
    inviteBeside: {
      flexGrow: 1,
      flexShrink: 1,
      flexBasis: size["qr-beside"],
      minWidth: 0,
      gap: spacing.md,
    },
    inviteGuests: { flexDirection: "row" },
    inviteSaid: {
      color: palette.muted,
      ...fine,
      paddingHorizontal: spacing.md,
    },
    inviteWays: { gap: spacing.xs },
    inviteWay,
    inviteWayOn: {
      ...inviteWay,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 0.4),
    },
    inviteRadio: {
      ...round,
      width: RADIO,
      height: RADIO,
      marginTop: RADIO_TOP,
      backgroundColor: palette.bubble,
    },
    inviteRadioOn: {
      ...round,
      width: RADIO,
      height: RADIO,
      marginTop: RADIO_TOP,
      borderWidth: 4,
      borderColor: palette.primary,
      backgroundColor: palette.surface,
    },
    inviteWaySaid: {
      flex: 1,
      minWidth: 0,
      flexDirection: "row",
      flexWrap: "wrap",
      alignItems: "center",
      columnGap: spacing.sm,
    },
    inviteWayName: {
      color: palette.text,
      ...typography.body,
      fontWeight: 500,
    },
    inviteWayAddress: { color: palette.muted, ...typography.code },
    inviteRevoke: {
      alignSelf: "flex-start",
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.rise,
      borderRadius: rounded.md,
      backgroundColor: palette.bubble,
    },
    inviteRevokeText: {
      color: palette.text,
      ...typography.body,
      fontWeight: 500,
    },
    inviteTitle: { flex: 1, color: palette.text, ...typography.title },
    inviteGood: {
      ...noted,
      color: palette.ok,
      backgroundColor: palette["ok-soft"],
    },
    inviteBad: {
      ...noted,
      color: palette.danger,
      backgroundColor: palette["danger-soft"],
    },
    deviceLinked: { color: palette.ok, ...typography.small },
    deviceWrong: { color: palette.danger, ...typography.small },
    runnerHead: {
      ...middle,
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: ROW_GAP,
    },
    runnerAdd: {
      ...middle,
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: ROW_GAP,
    },
    runnerFold: { paddingHorizontal: spacing.sm, paddingTop: spacing.xs },
    runnerAddText: { color: palette.muted, ...typography.body },
    runnerText: {
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
      alignSelf: "flex-start",
    },
    runnerEnter: {
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.rise,
      borderRadius: rounded.md,
      backgroundColor: palette.text,
    },
    runnerEnterText: { color: palette.canvas, ...fine, fontWeight: 600 },
    tableReading: {
      width: size.label,
      height: READING,
      borderRadius: rounded.sm,
      backgroundColor: palette.bubble,
    },
    runnerAccounts: { gap: spacing.sm },
    runnerAccount: account,
    runnerAccountOn: { ...account, borderColor: palette.primary },
    runnerAccountLines: { flex: 1, minWidth: 0, gap: spacing.ring },
    runnerAccountName: {
      color: palette.text,
      ...typography.small,
      lineHeight: LINE,
      fontWeight: 500,
    },
    runnerLogin: {
      gap: spacing.sm,
      padding: spacing.md,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: ACCOUNT_ROUND,
    },
    runnerSteps: { gap: spacing.sm },
    runnerLine: { ...middle, gap: spacing.sm },
    runnerSaid: { flex: 1, minWidth: 0, color: palette.muted, ...fine },
    signingSaid: { flex: 1, minWidth: 0, ...middle, gap: spacing.rise },
    runnerValue: {
      ...middle,
      gap: spacing.ring,
      minWidth: 0,
      paddingLeft: spacing.md,
      paddingRight: spacing.xs,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
      backgroundColor: palette.canvas,
    },
    runnerValueText: { flex: 1, minWidth: 0, color: palette.text, ...fine },
    runnerValueCode: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.code,
    },
    tableMark: {
      width: size.mark,
      height: size.mark,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.md,
      backgroundColor: palette.bubble,
    },
    tableMarkPicture: { width: PICTURE, height: PICTURE },
    tableMarkLetter: {
      color: palette.muted,
      ...typography.body,
      fontSize: LETTER,
      fontWeight: 600,
    },
    tableWarn: { color: palette.warn, ...fine },
    tableBelow: { paddingHorizontal: spacing.lg, paddingBottom: spacing.lg },
    fieldBad: { boxShadow: `0 0 0 1px ${palette.danger}` },
    formButtons: { ...formButtons, paddingTop: spacing.xs },
    formButtonsNear: formButtons,
    formSave: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
      borderRadius: rounded.md,
      backgroundColor: palette.text,
    },
    formSaveOff: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
      borderRadius: rounded.md,
      backgroundColor: palette.bubble,
    },
    formSaveText: {
      color: palette.canvas,
      ...typography.body,
      fontWeight: 600,
    },
    formSaveOffText: {
      color: palette.muted,
      ...typography.body,
      fontWeight: 600,
    },
    formCancel: {
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    formEmpty: {
      alignItems: "center",
      paddingVertical: spacing.xl + spacing.xs,
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.lg,
      backgroundColor: palette.raised,
    },
    formEmptyText: { color: palette.muted, ...typography.body },
    deskAdd: {
      ...middle,
      gap: spacing.rise,
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    deskAddText: {
      color: palette.muted,
      ...typography.small,
      lineHeight: LINE,
    },
    spanPick: { width: SPAN },
    countCard: { gap: spacing.xl + spacing.xs },
    countTotals: { flexDirection: "row", gap: spacing.lg },
    countFigure: { flex: 1, minWidth: 0, gap: spacing.xs },
    countValue: {
      color: palette.text,
      ...typography.heading,
      fontSize: COUNT,
      lineHeight: COUNT_LINE,
    },
    countName: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.small,
      lineHeight: LINE,
      fontWeight: 500,
    },
    countChart: { gap: spacing.sm },
    countBars: {
      flexDirection: "row",
      alignItems: "flex-end",
      gap: BAR_GAP,
      height: DESK_CHART,
      borderBottomWidth: 1,
      borderBottomColor: palette.line,
    },
    countSlot: {
      flex: 1,
      minWidth: 0,
      height: "100%",
      justifyContent: "flex-end",
    },
    countBar: {
      minHeight: spacing.ring,
      borderTopLeftRadius: BAR_GAP,
      borderTopRightRadius: BAR_GAP,
      backgroundColor: palette.primary,
    },
    countEnds: { flexDirection: "row", justifyContent: "space-between" },
    dressNow: {
      width: size.avatar + BADGE_OUT,
      height: size.avatar + BADGE_OUT,
    },
    dressBadge: {
      ...round,
      position: "absolute",
      right: 0,
      bottom: 0,
      width: BADGE,
      height: BADGE,
      alignItems: "center",
      justifyContent: "center",
      backgroundColor: palette.text,
    },
    dressRows: { gap: spacing.lg },
    dressChoices: {
      flexDirection: "row",
      flexWrap: "wrap",
      gap: spacing.xs,
    },
    dressPresets: { maxWidth: PRESETS * (TILE + spacing.xs) - spacing.xs },
    dressChoice: {
      margin: spacing.ring,
      padding: 2 * spacing.ring,
      borderRadius: rounded.md + 2 * spacing.ring,
    },
    dressChoiceOn: {
      margin: spacing.ring,
      padding: spacing.ring,
      borderWidth: spacing.ring,
      borderColor: palette.primary,
      borderRadius: rounded.md + 2 * spacing.ring,
    },
    dressDot: {
      ...round,
      margin: spacing.ring,
      padding: 2 * spacing.ring,
    },
    dressDotOn: {
      ...round,
      margin: spacing.ring,
      padding: spacing.ring,
      borderWidth: spacing.ring,
      borderColor: palette.primary,
    },
    dressPaint: { ...round, width: size.dot, height: size.dot },
  } as const;
}
