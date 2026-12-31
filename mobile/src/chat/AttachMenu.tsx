import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import type { Choices } from "./choices";
import { ICON, type Sheet } from "./look";

export function AttachMenu({
  choices,
  styles,
  scheme,
}: {
  readonly choices: Choices;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const wide = useWide();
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
      <Press
        testID="attach"
        label={words.attach}
        state={{ expanded: open }}
        onPress={wide ? choices.files : () => setOpen(!open)}
        styles={styles}
        look="iconButton"
      >
        <Icon name="add" size={ICON} color={palette.muted} />
      </Press>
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
