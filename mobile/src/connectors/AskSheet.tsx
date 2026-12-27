import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import type { SettingsOption } from "../link/link";
import { PAGE_ICON, pageSheets } from "../page/look";
import { Sheet, SheetHead } from "../page/Sheet";
import { sheet } from "../page/store";
import { palettes, useScheme } from "../theme";
import { words } from "../words";

export function AskSheet({
  chosen,
  options,
  onChoose,
  onClose,
}: {
  readonly chosen: string;
  readonly options: readonly SettingsOption[];
  readonly onChoose: (ask: string) => void;
  readonly onClose: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];
  const id = useId();

  return (
    <Sheet id={id} testID="connector-ask-sheet" onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.sheetHead}>
          <Text accessibilityRole="header" style={styles.sheetTitle}>
            {words.connectorAsk}
          </Text>
        </View>
      </SheetHead>
      <FlatList
        role="radiogroup"
        data={options}
        keyExtractor={(option) => option.id}
        renderItem={({ item }) => (
          <Pressable
            testID={`connector-ask-${item.id}`}
            role="radio"
            aria-checked={item.id === chosen}
            onPress={() => {
              tick();
              onChoose(item.id);
              sheet.leave(id, onClose);
            }}
            style={({ pressed }) =>
              pressed ? styles.choicePressed : styles.choice
            }
          >
            <Text style={styles.choiceText}>{item.label}</Text>
            {item.id === chosen ? (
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
