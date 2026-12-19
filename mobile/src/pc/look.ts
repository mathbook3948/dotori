import { StyleSheet } from "react-native";
import { palettes, rounded, spacing } from "../theme";

const BUTTON = 36;

export const SCAN_ICON = 24;

const night = palettes.dark;

export const scanSheet = StyleSheet.create({
  screen: { flex: 1, backgroundColor: night.canvas },
  camera: { flex: 1 },
  top: {
    position: "absolute",
    top: 0,
    left: 0,
    right: 0,
    paddingHorizontal: spacing.xl,
  },
  close: {
    width: BUTTON + spacing.sm,
    height: BUTTON + spacing.sm,
    marginTop: spacing.sm,
    alignItems: "center",
    justifyContent: "center",
    borderRadius: rounded.full,
    backgroundColor: night.bubble,
  },
});

export const SCAN_INK = night.text;
