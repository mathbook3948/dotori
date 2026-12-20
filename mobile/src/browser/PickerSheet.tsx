import { useState } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { moving, type Sheet } from "../chat/look";
import { tick } from "../feel";
import { words } from "../words";
import type { PickOption, Picker } from "./screen";
import { browser } from ".";

export function PickerSheet({
  picker,
  styles,
}: {
  readonly picker: Picker;
  readonly styles: Sheet;
}) {
  const [typed, setTyped] = useState<string | null>(null);

  function cancel() {
    tick();
    browser.pickCancel();
  }

  function chosen(option: PickOption) {
    tick();
    browser.pick(Number(option.id));
  }

  function put(value: string) {
    tick();
    browser.pick(value);
  }

  const select = picker.kind === "select" ? picker : null;
  const value = picker.kind === "value" ? picker.value : null;
  const files = picker.kind === "files";
  const title =
    select !== null
      ? words.selectTitle
      : value !== null
        ? words.valueTitle
        : words.filesOnPc;
  const shut = files ? words.close : words.cancel;

  return (
    <Animated.View
      testID="browser-picker"
      style={[styles.pickerCard, moving.entering]}
    >
      <Text style={styles.askTitle}>{title}</Text>
      {select === null ? null : (
        <FlatList
          data={select.options}
          keyExtractor={(option) => option.id}
          renderItem={({ item }) => (
            <Pressable
              testID={`picker-option-${item.id}`}
              role="radio"
              aria-checked={Number(item.id) === select.selected}
              disabled={item.disabled}
              onPress={() => chosen(item)}
              style={
                Number(item.id) === select.selected
                  ? styles.pickerChosen
                  : styles.pickerOption
              }
            >
              <Text
                style={item.disabled ? styles.pickerOff : styles.pickerText}
              >
                {item.label}
              </Text>
            </Pressable>
          )}
          style={styles.pickerList}
        />
      )}
      {value === null ? null : (
        <TextInput
          testID="picker-value"
          value={typed ?? value}
          onChangeText={setTyped}
          onSubmitEditing={() => put(typed ?? value)}
          autoCapitalize="none"
          autoCorrect={false}
          autoFocus
          style={styles.pickerField}
        />
      )}
      <View style={styles.askButtons}>
        <Pressable
          testID="picker-cancel"
          accessibilityRole="button"
          onPress={cancel}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{shut}</Text>
        </Pressable>
        {value === null ? null : (
          <Pressable
            testID="picker-put"
            accessibilityRole="button"
            onPress={() => put(typed ?? value)}
            style={styles.allowButton}
          >
            <Text style={styles.allowText}>{words.put}</Text>
          </Pressable>
        )}
      </View>
    </Animated.View>
  );
}
