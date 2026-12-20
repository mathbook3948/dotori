import { Ionicons } from "@expo/vector-icons";
import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { ICON, type Sheet } from "./look";

export type Choices = {
  readonly photos: () => void;
  readonly camera: () => void;
  readonly files: () => void;
};

export function AttachMenu({
  choices,
  styles,
  scheme,
}: {
  readonly choices: Choices;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [open, setOpen] = useState(false);
  const palette = palettes[scheme];

  function chose(choice: () => void) {
    return () => {
      setOpen(false);
      choice();
    };
  }

  return (
    <View style={styles.pickTray}>
      <Pressable
        testID="attach"
        accessibilityRole="button"
        accessibilityLabel={words.attach}
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen(!open)}
        style={styles.iconButton}
      >
        <Ionicons name="add" size={ICON} color={palette.muted} />
      </Pressable>
      {open ? (
        <View testID="pick-tray" style={styles.pickTray}>
          <Pressable
            testID="pick-photos"
            accessibilityRole="button"
            onPress={chose(choices.photos)}
            style={styles.pickButton}
          >
            <Text style={styles.pickText}>{words.photoLibrary}</Text>
          </Pressable>
          <Pressable
            testID="pick-files"
            accessibilityRole="button"
            onPress={chose(choices.files)}
            style={styles.pickButton}
          >
            <Text style={styles.pickText}>{words.files}</Text>
          </Pressable>
        </View>
      ) : null}
    </View>
  );
}
