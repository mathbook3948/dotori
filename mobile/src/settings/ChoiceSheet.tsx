import { Ionicons } from "@expo/vector-icons";
import { Modal, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { moving, sheets } from "../chat/look";
import { tick } from "../feel";
import type { SettingsOption } from "../link/link";
import { PAGE_ICON, pageSheets } from "../page/look";
import { Group } from "../page/Rows";
import { palettes, useScheme } from "../theme";
import { words } from "../words";

export type Choosing = {
  readonly title: string;
  readonly under: string | null;
  readonly chosen: string;
  readonly options: readonly SettingsOption[];
  readonly choose: (option: string) => void;
};

export function ChoiceSheet({
  choosing,
  onClose,
}: {
  readonly choosing: Choosing;
  readonly onClose: () => void;
}) {
  const styles = sheets[useScheme()];
  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={onClose}
    >
      <Animated.View style={[styles.scrim, moving.scrim]} />
      <Pressable
        testID="choice-away"
        accessibilityRole="button"
        accessibilityLabel={words.jobClose}
        style={styles.overlay}
        onPress={onClose}
      />
      <Animated.View
        testID="choice-sheet"
        style={[styles.jobSheetSpot, moving.sheet]}
        pointerEvents="box-none"
      >
        <SafeAreaView edges={["bottom"]} style={styles.jobSheet}>
          <Options choosing={choosing} onClose={onClose} />
        </SafeAreaView>
      </Animated.View>
    </Modal>
  );
}

function Options({
  choosing,
  onClose,
}: {
  readonly choosing: Choosing;
  readonly onClose: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];

  function chose(option: string) {
    tick();
    choosing.choose(option);
    onClose();
  }

  return (
    <View style={styles.sheetBody}>
      <View style={styles.sheetHead}>
        <Text accessibilityRole="header" style={styles.sheetTitle}>
          {choosing.title}
        </Text>
        {choosing.under === null ? null : (
          <Text style={styles.sheetUnder}>{choosing.under}</Text>
        )}
      </View>
      <Group>
        <View accessibilityRole="radiogroup">
          {choosing.options.map((option) => (
            <Pressable
              key={option.id}
              testID={`choice-${option.id}`}
              role="radio"
              aria-checked={option.id === choosing.chosen}
              onPress={() => chose(option.id)}
              style={({ pressed }) =>
                pressed ? styles.rowPressed : styles.row
              }
            >
              <Text style={styles.choiceText}>{option.label}</Text>
              {option.id === choosing.chosen ? (
                <Ionicons
                  name="checkmark"
                  size={PAGE_ICON}
                  color={palette.primary}
                />
              ) : null}
            </Pressable>
          ))}
        </View>
      </Group>
    </View>
  );
}
