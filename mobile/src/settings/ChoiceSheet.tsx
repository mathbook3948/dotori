import { Ionicons } from "@expo/vector-icons";
import { FlatList, Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import type { SettingsOption } from "../link/link";
import { PAGE_ICON, pageSheets } from "../page/look";
import { Sheet } from "../page/Sheet";
import { palettes, useScheme } from "../theme";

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
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];

  function chose(option: string) {
    tick();
    choosing.choose(option);
    onClose();
  }

  return (
    <Sheet testID="choice-sheet" onClose={onClose}>
      <View style={styles.sheetHead}>
        <Text accessibilityRole="header" style={styles.sheetTitle}>
          {choosing.title}
        </Text>
        {choosing.under === null ? null : (
          <Text style={styles.sheetUnder}>{choosing.under}</Text>
        )}
      </View>
      <FlatList
        role="radiogroup"
        data={choosing.options}
        keyExtractor={(option) => option.id}
        renderItem={({ item }) => (
          <Pressable
            testID={`choice-${item.id}`}
            role="radio"
            aria-checked={item.id === choosing.chosen}
            onPress={() => chose(item.id)}
            style={({ pressed }) =>
              pressed ? styles.choicePressed : styles.choice
            }
          >
            <Text style={styles.choiceText}>{item.label}</Text>
            {item.id === choosing.chosen ? (
              <Ionicons
                name="checkmark"
                size={PAGE_ICON}
                color={palette.primary}
              />
            ) : null}
          </Pressable>
        )}
        style={styles.sheetList}
        contentContainerStyle={styles.sheetBody}
      />
    </Sheet>
  );
}
