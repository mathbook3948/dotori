import { StyleSheet } from "react-native";
import {
  palettes,
  rounded,
  soft,
  spacing,
  typography,
  type Scheme,
} from "../theme";

export const ICON = 20;
export const BUTTON = 36;
export const ROW = 48;

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  const rim =
    scheme === "dark" ? { borderTopWidth: 1, borderTopColor: palette.rim } : {};
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    page: {
      flex: 1,
      justifyContent: "center",
      paddingHorizontal: spacing.xl,
      gap: spacing.lg,
    },
    title: { color: palette.text, ...typography.heading },
    field: {
      ...rim,
      height: ROW,
      flexDirection: "row",
      alignItems: "center",
      paddingLeft: spacing.lg,
      paddingRight: spacing.xs,
      borderRadius: rounded.field,
      backgroundColor: palette.surface,
      boxShadow: soft(scheme, 1),
    },
    input: {
      flex: 1,
      color: palette.text,
      outlineStyle: "solid",
      outlineWidth: 0,
      ...typography.body,
    },
    iconButton: {
      width: BUTTON,
      height: BUTTON,
      alignItems: "center",
      justifyContent: "center",
    },
    failure: { color: palette.danger, ...typography.small },
    join: {
      height: ROW,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.field,
      backgroundColor: palette.text,
    },
    joinOff: {
      height: ROW,
      alignItems: "center",
      justifyContent: "center",
      borderRadius: rounded.field,
      backgroundColor: palette.bubble,
    },
    joinText: { color: palette.canvas, ...typography.title },
    joinTextOff: { color: palette.muted, ...typography.title },
  });
}

export const sheets = { light: sheet("light"), dark: sheet("dark") };
