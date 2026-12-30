import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import type { SettingsOption } from "../link/link";
import { palettes, useScheme } from "../theme";
import { PAGE_ICON, pageSheets } from "./look";
import { Sheet, SheetHead } from "./Sheet";
import { sheet } from "./store";

export function ChoiceSheet({
  of,
  title,
  under = null,
  chosen,
  options,
  onChoose,
  onClose,
}: {
  readonly of: "choice" | "connector-ask";
  readonly title: string;
  readonly under?: string | null;
  readonly chosen: string;
  readonly options: readonly SettingsOption[];
  readonly onChoose: (option: string) => void;
  readonly onClose: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];
  const id = useId();

  return (
    <Sheet id={id} testID={`${of}-sheet`} onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.sheetHead}>
          <Text accessibilityRole="header" style={styles.sheetTitle}>
            {title}
          </Text>
          {under === null ? null : (
            <Text style={styles.sheetUnder}>{under}</Text>
          )}
        </View>
      </SheetHead>
      <FlatList
        role="radiogroup"
        data={options}
        keyExtractor={(option) => option.id}
        renderItem={({ item }) => (
          <Pressable
            testID={`${of}-${item.id}`}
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
