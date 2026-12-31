import {
  palettes,
  rounded,
  size,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

const PANE_EDGE = 40;
const TUCKED = (size["button-icon"] - size.button) / 2;
const ROW_GAP = 10;
const FACT_ROOM = spacing.md;
const FACT_OUT = 0 - FACT_ROOM;
const FACT_ROW = 34;
const PANE_HEAD = 28;
const NAV_ROW = 38;
const NAV_TOP = 24;
const LINE = typography.body.lineHeight;
const SWITCH = 44;
const FILES = 72;
const SITE_LABEL = 72;
const NEXT_SHARE = "45%";
const SUBJECT_SHARE = "30%";

export function paneParts(scheme: Scheme) {
  const palette = palettes[scheme];
  const tight = { ...typography.caption, lineHeight: LINE } as const;
  const said = { ...typography.small, lineHeight: LINE } as const;
  const middle = { flexDirection: "row", alignItems: "center" } as const;
  const row = {
    ...middle,
    gap: spacing.lg,
    paddingHorizontal: spacing.lg,
    paddingVertical: ROW_GAP,
  } as const;
  const navRow = {
    ...middle,
    gap: ROW_GAP,
    height: NAV_ROW,
    paddingHorizontal: spacing.md,
    borderRadius: rounded.md,
  } as const;
  const rowButton = {
    width: size["row-button"],
    height: size["row-button"],
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.md,
  } as const;
  const detailBody = {
    borderRadius: rounded.md,
    backgroundColor: palette.canvas,
    paddingHorizontal: spacing.lg,
    paddingVertical: spacing.md,
  } as const;
  const factRow = {
    minHeight: FACT_ROW,
    flexDirection: "row",
    alignItems: "flex-start",
    gap: spacing.md,
    paddingLeft: FACT_ROOM,
    paddingRight: spacing.xs,
    paddingVertical: spacing.rise,
    borderRadius: rounded.lg,
  } as const;
  return {
    overDanger: { backgroundColor: palette["danger-soft"] },
    paneRoom: {
      flex: 1,
      alignItems: "center",
      padding: spacing.group,
      backgroundColor: palette.scrim,
    },
    paneUnder: { display: "none" },
    pane: {
      flex: 1,
      flexDirection: "row",
      width: "100%",
      maxWidth: size.kept,
      borderTopWidth: 1,
      borderTopColor: palette.rim,
      borderRadius: rounded.xl,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
      overflow: "hidden",
    },
    paneMain: { flex: 1, minWidth: 0 },
    paneHead: {
      gap: spacing.xs,
      paddingHorizontal: PANE_EDGE,
      paddingTop: PANE_HEAD,
    },
    paneHeadUnder: { paddingBottom: spacing.sm },
    paneHeadBare: { height: spacing.sm },
    paneTop: { ...middle, gap: spacing.md },
    paneBack: { marginLeft: TUCKED },
    paneClose: { ...middle, marginRight: TUCKED },
    paneEnd: middle,
    paneTitle: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.heading,
    },
    paneAbout: { color: palette.muted, ...typography.small },
    paneLink: {
      color: palette.text,
      ...typography.small,
      fontWeight: 600,
      textDecorationLine: "underline",
    },
    paneSearchTitle: { paddingVertical: spacing.md },
    paneSearchUnder: { paddingTop: spacing.xs, paddingBottom: spacing.md },
    paneSearchBeside: { width: size.search, marginRight: spacing.md },
    paneSearch: {
      borderRadius: rounded.field,
      backgroundColor: palette.canvas,
      ...middle,
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.rise,
    },
    paneSearchInput: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...said,
      padding: 0,
      outlineStyle: "solid",
      outlineWidth: 0,
    },
    paneBody: { flex: 1 },
    paneInside: {
      paddingHorizontal: PANE_EDGE,
      paddingTop: spacing.xl,
      paddingBottom: PANE_EDGE,
    },
    paneSaid: { color: palette.muted, ...tight, paddingVertical: spacing.sm },
    paneNav: {
      flexGrow: 0,
      width: size.sidebar,
      borderRightWidth: 1,
      borderRightColor: palette.line,
    },
    paneNavInside: {
      gap: spacing.ring,
      paddingHorizontal: spacing.md,
      paddingTop: NAV_TOP,
      paddingBottom: spacing.lg,
    },
    paneNavFirst: { paddingBottom: ROW_GAP },
    navRow,
    navRowOn: { ...navRow, backgroundColor: palette.bubble },
    navText: { flex: 1, color: palette.text, ...typography.body },
    navTextOn: {
      flex: 1,
      color: palette.text,
      ...typography.body,
      fontWeight: 600,
    },
    navCount: { color: palette.muted, ...tight },
    table: {
      borderWidth: 1,
      borderColor: palette.line,
      borderRadius: rounded.lg,
      backgroundColor: palette.raised,
      overflow: "hidden",
    },
    tableHead: row,
    tableHeadText: { color: palette.muted, ...tight, fontWeight: 600 },
    tableLine: { borderTopWidth: 1, borderTopColor: palette.line },
    tableLineSought: {
      borderTopWidth: 1,
      borderTopColor: palette.line,
      backgroundColor: palette.selection,
    },
    tableCells: row,
    tableNamed: {
      ...middle,
      flexGrow: 0,
      flexShrink: 0,
      flexBasis: NEXT_SHARE,
      minWidth: 0,
      gap: spacing.md,
    },
    tableNamedWide: { ...middle, flex: 1, minWidth: 0, gap: spacing.md },
    tableRest: { flex: 1, minWidth: 0 },
    tableSwitch: { ...middle, width: SWITCH },
    tableFiles: { width: FILES },
    tableEnd: {
      width: size["row-button"],
      alignItems: "center",
      justifyContent: "center",
    },
    tableButton: rowButton,
    tableButtonAway: { ...rowButton, opacity: 0 },
    tableLines: { flex: 1, minWidth: 0 },
    tableName: { color: palette.text, ...typography.body, fontWeight: 600 },
    tableUnder: { color: palette.muted, ...tight },
    tableSaid: { color: palette.text, ...said },
    tableSaidFaint: { color: palette.muted, ...said },
    tableWrong: {
      color: palette.danger,
      ...tight,
      paddingHorizontal: spacing.lg,
      paddingBottom: spacing.lg,
    },
    tablePath: { flex: 1, color: palette.text, ...typography.code },
    tableFold: { paddingHorizontal: spacing.lg, paddingBottom: spacing.lg },
    tableFile: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
    },
    tableFileText: { color: palette.text, ...typography.code },
    detail: { gap: spacing.group },
    detailTop: { gap: spacing.lg },
    detailAbout: { color: palette.text, ...typography.body },
    detailSite: { ...middle, gap: spacing.lg },
    detailSiteLabel: { width: SITE_LABEL, color: palette.muted, ...tight },
    detailSiteName: { ...middle, flex: 1, minWidth: 0, gap: spacing.md },
    detailPart: { gap: spacing.md },
    detailPartHead: {
      ...middle,
      justifyContent: "space-between",
      height: PANE_HEAD,
    },
    detailTools: { ...middle, gap: spacing.xs },
    detailBody,
    detailEdit: {
      ...detailBody,
      borderWidth: 1,
      borderColor: palette.canvas,
    },
    detailRefused: {
      boxShadow: `0 0 0 ${String(spacing.ring)}px ${palette.danger}`,
    },
    detailRefusal: { color: palette.danger, ...tight },
    detailGrows: { ...typography.body, opacity: 0 },
    detailField: {
      position: "absolute",
      inset: 0,
      color: palette.text,
      ...typography.body,
      padding: 0,
      outlineStyle: "solid",
      outlineWidth: 0,
      overflow: "hidden",
    },
    factHeadingOpens: {
      ...middle,
      gap: spacing.sm,
      marginHorizontal: FACT_OUT,
      paddingHorizontal: FACT_ROOM,
      paddingTop: spacing.xs,
      paddingBottom: spacing.xs,
      marginBottom: spacing.xs,
      borderRadius: rounded.lg,
    },
    factJoined: {
      flexDirection: "row",
      flexWrap: "wrap",
      columnGap: spacing.group,
      rowGap: spacing.md,
      paddingLeft: spacing.xl + spacing.xs,
      paddingBottom: spacing.md,
    },
    factJoinedTitle: { color: palette.muted, ...tight, fontWeight: 600 },
    factJoinedRow: { ...middle, gap: spacing.xs, height: PANE_HEAD },
    factJoinedUnder: {
      ...middle,
      gap: spacing.xs,
      height: PANE_HEAD,
      paddingLeft: spacing.md,
    },
    factJoinedName: { flexShrink: 1, color: palette.text, ...said },
    factDay: {
      color: palette.muted,
      ...tight,
      fontWeight: 600,
      paddingBottom: spacing.xs,
    },
    factRest: {
      color: palette.muted,
      ...typography.title,
      paddingTop: spacing.xs,
      paddingBottom: spacing.sm,
    },
    factHeading: {
      ...middle,
      gap: spacing.sm,
      paddingTop: spacing.xs,
      paddingBottom: spacing.sm,
    },
    factHeadingName: {
      flexShrink: 1,
      color: palette.text,
      ...typography.title,
    },
    factHeadingUnder: { flexShrink: 1, color: palette.muted, ...tight },
    factPart: { height: spacing.group },
    factPlace: { marginHorizontal: FACT_OUT, borderRadius: rounded.lg },
    factPlaceOpen: {
      marginHorizontal: FACT_OUT,
      borderRadius: rounded.lg,
      backgroundColor: palette.canvas,
    },
    factRow,
    factWords: {
      flex: 1,
      minWidth: 0,
      color: palette.text,
      ...typography.body,
    },
    factSubject: {
      maxWidth: SUBJECT_SHARE,
      color: palette.muted,
      ...tight,
    },
    factButton: {
      ...rowButton,
      marginVertical: (LINE - size["row-button"]) / 2,
    },
    factButtonAway: {
      ...rowButton,
      marginVertical: (LINE - size["row-button"]) / 2,
      opacity: 0,
    },
    factMore: {
      paddingHorizontal: FACT_ROOM,
      paddingTop: spacing.xs,
      paddingBottom: spacing.md,
    },
    factHeard: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
      paddingVertical: spacing.xs,
    },
    factQuote: {
      width: spacing.md,
      color: palette.muted,
      ...typography.heading,
      fontWeight: 400,
      lineHeight: spacing.xl,
    },
    factHeardMain: { flex: 1, minWidth: 0, gap: spacing.ring },
    factHeardText: { color: palette.text, ...typography.small },
    factHeardMeta: { flexDirection: "row", gap: spacing.sm },
    factHeardWhen: { color: palette.muted, ...typography.hint },
    factAround: {
      flexDirection: "row",
      alignItems: "flex-start",
      gap: spacing.sm,
      marginLeft: spacing.md,
      paddingHorizontal: spacing.sm,
      paddingVertical: spacing.xs,
      borderRadius: rounded.md,
    },
    factAroundMain: { flex: 1, minWidth: 0, gap: spacing.xs },
    factAroundLabel: { color: palette.muted, ...tight, fontWeight: 600 },
    factAroundText: { color: palette.text, ...tight },
    factAroundWhen: { color: palette.muted, ...tight },
  } as const;
}
