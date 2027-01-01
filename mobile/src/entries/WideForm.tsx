import type { ReactNode } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { FormRow } from "../page/Form";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import type { Labeled } from "./Form";

export function WideFields({ children }: { readonly children: ReactNode }) {
  const styles = useSheet();
  return <View style={styles.formRows}>{children}</View>;
}

export function WideInput({
  label,
  hint = "",
  bad = false,
  disabled,
  onSubmit,
  onBlur,
  testID,
  value,
  onChangeText,
  placeholder,
  secureTextEntry,
  maxLength,
  autoCapitalize = "none",
}: Labeled) {
  const styles = useSheet();
  return (
    <FormRow label={label} under={hint} holds="field">
      <View style={[styles.field, bad ? styles.fieldBad : null]}>
        <TextInput
          testID={testID}
          accessibilityLabel={label}
          value={value}
          onChangeText={onChangeText}
          editable={!disabled}
          placeholder={placeholder}
          placeholderTextColor={palettes[useScheme()].muted}
          autoCapitalize={autoCapitalize}
          maxLength={maxLength}
          secureTextEntry={secureTextEntry}
          autoCorrect={false}
          onSubmitEditing={onSubmit}
          onBlur={onBlur}
          style={styles.fieldInput}
        />
      </View>
    </FormRow>
  );
}

export function WideNote({
  testID,
  text,
  warns = false,
}: {
  readonly testID: string;
  readonly text: string;
  readonly warns?: boolean;
}) {
  const styles = useSheet();
  return (
    <Text testID={testID} style={warns ? styles.tableWarn : styles.formAlarm}>
      {keptTogether(text)}
    </Text>
  );
}

export function WideButtons({
  testID,
  near = false,
  label,
  disabled,
  onPress,
  onCancel,
}: {
  readonly testID: string;
  readonly near?: boolean;
  readonly label: string;
  readonly disabled: boolean;
  readonly onPress: () => void;
  readonly onCancel: (() => void) | null;
}) {
  const styles = useSheet();
  return (
    <View style={near ? styles.formButtonsNear : styles.formButtons}>
      {onCancel === null ? null : (
        <Pressable
          testID={`${testID}-cancel`}
          accessibilityRole="button"
          onPress={onCancel}
          style={styles.formCancel}
        >
          <Text style={styles.formNote}>{words.cancel}</Text>
        </Pressable>
      )}
      <Pressable
        testID={testID}
        accessibilityRole="button"
        disabled={disabled}
        onPress={onPress}
        style={disabled ? styles.formSaveOff : styles.formSave}
      >
        <Text style={disabled ? styles.formSaveOffText : styles.formSaveText}>
          {label}
        </Text>
      </Pressable>
    </View>
  );
}

export function WideEmpty({
  testID,
  said,
}: {
  readonly testID: string;
  readonly said: string;
}) {
  const styles = useSheet();
  return (
    <View testID={testID} style={styles.formEmpty}>
      <Text style={styles.formEmptyText}>
        {keptTogether(said === "" ? words.nothingYet : said)}
      </Text>
    </View>
  );
}
