import { StyleSheet } from "react-native";
import { palettes, spacing } from "../theme";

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
  close: { alignSelf: "flex-start", marginTop: spacing.sm },
});
