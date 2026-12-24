import { Ionicons } from "@expo/vector-icons";
import { useId } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import type { SettingsOption, SettingsPart, SettingsRow } from "../link/link";
import { PAGE_ICON, pageSheets } from "../page/look";
import { Sheet, SheetHead } from "../page/Sheet";
import { sheet } from "../page/store";
import { palettes, useScheme } from "../theme";
import { settings } from ".";

type Choosing = {
  readonly title: string;
  readonly under: string | null;
  readonly chosen: string;
  readonly options: readonly SettingsOption[];
  readonly choose: (option: string) => void;
};

function ChoiceSheet({
  choosing,
  onClose,
}: {
  readonly choosing: Choosing;
  readonly onClose: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];
  const id = useId();

  return (
    <Sheet id={id} testID="choice-sheet" onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.sheetHead}>
          <Text accessibilityRole="header" style={styles.sheetTitle}>
            {choosing.title}
          </Text>
          {choosing.under === null ? null : (
            <Text style={styles.sheetUnder}>{choosing.under}</Text>
          )}
        </View>
      </SheetHead>
      <FlatList
        role="radiogroup"
        data={choosing.options}
        keyExtractor={(option) => option.id}
        renderItem={({ item }) => (
          <Pressable
            testID={`choice-${item.id}`}
            role="radio"
            aria-checked={item.id === choosing.chosen}
            onPress={() => {
              tick();
              choosing.choose(item.id);
              sheet.leave(id, onClose);
            }}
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

export function RowChoice({
  part,
  row,
  under,
  onClose,
}: {
  readonly part: SettingsPart;
  readonly row: SettingsRow;
  readonly under: string | null;
  readonly onClose: () => void;
}) {
  if (row.value.kind !== "choice") {
    return null;
  }
  return (
    <ChoiceSheet
      choosing={{
        title: row.label,
        under,
        chosen: row.value.chosen,
        options: row.value.options,
        choose: (option) => settings.set(part, row.id, option),
      }}
      onClose={onClose}
    />
  );
}
