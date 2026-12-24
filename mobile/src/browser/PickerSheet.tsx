import { useState } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import type { Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { tick } from "../feel";
import { words } from "../words";
import type { PickOption, Picker } from "./screen";
import { browser } from ".";

function cancelPick() {
  tick();
  browser.pickCancel();
}

function PickerButtons({
  styles,
  declineLabel,
  onDecline,
  allowLabel,
  onAllow,
}: {
  readonly styles: Sheet;
  readonly declineLabel: string | null;
  readonly onDecline?: () => void;
  readonly allowLabel: string | null;
  readonly onAllow?: () => void;
}) {
  return (
    <View style={styles.askButtons}>
      {declineLabel === null ? null : (
        <Pressable
          testID="picker-cancel"
          accessibilityRole="button"
          onPress={onDecline}
          style={styles.declineButton}
        >
          <Text style={styles.declineText}>{declineLabel}</Text>
        </Pressable>
      )}
      {allowLabel === null ? null : (
        <Pressable
          testID="picker-put"
          accessibilityRole="button"
          onPress={onAllow}
          style={styles.allowButton}
        >
          <Text style={styles.allowText}>{allowLabel}</Text>
        </Pressable>
      )}
    </View>
  );
}

function SelectPicker({
  picker,
  styles,
}: {
  readonly picker: Extract<Picker, { readonly kind: "select" }>;
  readonly styles: Sheet;
}) {
  function chosen(option: PickOption) {
    tick();
    browser.pick(Number(option.id));
  }

  return (
    <>
      <Text style={styles.askTitle}>{words.selectTitle}</Text>
      <FlatList
        data={picker.options}
        keyExtractor={(option) => option.id}
        renderItem={({ item }) => (
          <Pressable
            testID={`picker-option-${item.id}`}
            role="radio"
            aria-checked={Number(item.id) === picker.selected}
            disabled={item.disabled}
            onPress={() => chosen(item)}
            style={
              Number(item.id) === picker.selected
                ? styles.pickerChosen
                : styles.pickerOption
            }
          >
            <Text style={item.disabled ? styles.pickerOff : styles.pickerText}>
              {item.label}
            </Text>
          </Pressable>
        )}
        style={styles.pickerList}
      />
      <PickerButtons
        styles={styles}
        declineLabel={words.cancel}
        onDecline={cancelPick}
        allowLabel={null}
      />
    </>
  );
}

function DialogPicker({
  picker,
  styles,
}: {
  readonly picker: Extract<Picker, { readonly kind: "dialog" }>;
  readonly styles: Sheet;
}) {
  const [typed, setTyped] = useState<string | null>(null);

  function answered(accept: boolean) {
    tick();
    browser.answer(
      accept,
      accept && picker.value !== null ? (typed ?? picker.value) : null,
    );
  }

  return (
    <>
      <Text style={styles.askTitle}>{words.dialogTitle}</Text>
      <Text testID="picker-message" style={styles.askValue}>
        {picker.message}
      </Text>
      {picker.value === null ? null : (
        <TextInput
          testID="picker-value"
          value={typed ?? picker.value}
          onChangeText={setTyped}
          onSubmitEditing={() => answered(true)}
          autoCapitalize="none"
          autoCorrect={false}
          autoFocus
          style={styles.pickerField}
        />
      )}
      <PickerButtons
        styles={styles}
        declineLabel={picker.asks ? words.cancel : null}
        onDecline={() => answered(false)}
        allowLabel={words.ok}
        onAllow={() => answered(true)}
      />
    </>
  );
}

function ValuePicker({
  picker,
  styles,
}: {
  readonly picker: Extract<Picker, { readonly kind: "value" }>;
  readonly styles: Sheet;
}) {
  const [typed, setTyped] = useState<string | null>(null);

  function done() {
    tick();
    browser.pick(typed ?? picker.value);
  }

  return (
    <>
      <Text style={styles.askTitle}>{words.valueTitle}</Text>
      <TextInput
        testID="picker-value"
        value={typed ?? picker.value}
        onChangeText={setTyped}
        onSubmitEditing={done}
        autoCapitalize="none"
        autoCorrect={false}
        autoFocus
        style={styles.pickerField}
      />
      <PickerButtons
        styles={styles}
        declineLabel={words.cancel}
        onDecline={cancelPick}
        allowLabel={words.put}
        onAllow={done}
      />
    </>
  );
}

function FilesPicker({ styles }: { readonly styles: Sheet }) {
  return (
    <>
      <Text style={styles.askTitle}>{words.filesOnPc}</Text>
      <PickerButtons
        styles={styles}
        declineLabel={words.close}
        onDecline={cancelPick}
        allowLabel={null}
      />
    </>
  );
}

function PickerBody({
  picker,
  styles,
}: {
  readonly picker: Picker;
  readonly styles: Sheet;
}) {
  if (picker.kind === "select") {
    return <SelectPicker picker={picker} styles={styles} />;
  }
  if (picker.kind === "dialog") {
    return <DialogPicker picker={picker} styles={styles} />;
  }
  if (picker.kind === "value") {
    return <ValuePicker picker={picker} styles={styles} />;
  }
  return <FilesPicker styles={styles} />;
}

export function PickerSheet({
  picker,
  styles,
}: {
  readonly picker: Picker;
  readonly styles: Sheet;
}) {
  return (
    <Animated.View
      testID="browser-picker"
      style={[styles.pickerCard, moving.entering]}
    >
      <PickerBody picker={picker} styles={styles} />
    </Animated.View>
  );
}
