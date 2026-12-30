import type { ReactNode } from "react";
import {
  Pressable,
  ScrollView,
  Text,
  TextInput,
  View,
  type TextInputProps,
} from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { keptTogether } from "../chat/keep";
import type { SiteIcon } from "../link/link";
import { useHeadRoom, useListEnd } from "../page/end";
import { palettes, placed, spacing, useScheme } from "../theme";
import { entrySheets } from "./look";
import { Mark, type MarkOf } from "./Mark";

export function FormScroll({
  flat = false,
  children,
}: {
  readonly flat?: boolean;
  readonly children: ReactNode;
}) {
  const styles = entrySheets[useScheme()];
  const end = useListEnd();
  const { room, lift } = useHeadRoom(!flat);
  return (
    <KeyboardAvoidingView behavior="padding" style={styles.sheetRoot}>
      <ScrollView
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="interactive"
        style={placed({ marginTop: lift })}
        contentContainerStyle={[
          styles.body,
          placed({ paddingTop: room + spacing.sm, paddingBottom: end }),
        ]}
      >
        {children}
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

export function FormHead({
  of,
  icon,
  title,
  under,
  lines = 1,
}: {
  readonly of: MarkOf;
  readonly icon: SiteIcon | null;
  readonly title: string;
  readonly under: string;
  readonly lines?: number;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <View style={styles.itemHead}>
      <Mark of={of} label={title} icon={icon} />
      <View style={styles.main}>
        <Text numberOfLines={1} style={styles.itemTitle}>
          {title}
        </Text>
        {under === "" ? null : (
          <Text numberOfLines={lines} style={styles.sub}>
            {keptTogether(under)}
          </Text>
        )}
      </View>
    </View>
  );
}

export function FormCard({
  away,
  children,
}: {
  readonly away: boolean;
  readonly children: ReactNode;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <View style={away ? styles.formCardAway : styles.formCard}>{children}</View>
  );
}

export function LabeledInput({
  label,
  hint,
  bad = false,
  disabled,
  onSubmit,
  testID,
  value,
  onChangeText,
  placeholder,
  secureTextEntry,
  maxLength,
  autoCapitalize = "none",
}: Pick<
  TextInputProps,
  | "autoCapitalize"
  | "maxLength"
  | "onChangeText"
  | "placeholder"
  | "secureTextEntry"
  | "testID"
  | "value"
> & {
  readonly label: string;
  readonly hint?: string;
  readonly bad?: boolean;
  readonly disabled: boolean;
  readonly onSubmit?: () => void;
}) {
  const scheme = useScheme();
  const styles = entrySheets[scheme];
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{label}</Text>
      <TextInput
        testID={testID}
        accessibilityLabel={label}
        value={value}
        onChangeText={onChangeText}
        editable={!disabled}
        placeholderTextColor={palettes[scheme].muted}
        autoCapitalize={autoCapitalize}
        maxLength={maxLength}
        secureTextEntry={secureTextEntry}
        placeholder={placeholder}
        autoCorrect={false}
        returnKeyType={onSubmit === undefined ? "next" : "done"}
        onSubmitEditing={onSubmit}
        style={bad ? styles.inputBad : styles.input}
      />
      {hint === undefined ? null : (
        <Text style={styles.fieldHint}>{keptTogether(hint)}</Text>
      )}
    </View>
  );
}

export function NoteBanner({
  testID,
  note,
}: {
  readonly testID: string;
  readonly note: { readonly text: string } | null;
}) {
  const styles = entrySheets[useScheme()];
  return note === null ? null : (
    <View testID={testID} style={styles.note}>
      <Text style={styles.noteText}>{keptTogether(note.text)}</Text>
    </View>
  );
}

export function PrimaryButton({
  testID,
  label,
  disabled,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly disabled: boolean;
  readonly onPress: () => void;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      disabled={disabled}
      onPress={onPress}
      style={disabled ? styles.saveOff : styles.save}
    >
      <Text style={disabled ? styles.saveOffText : styles.saveText}>
        {label}
      </Text>
    </Pressable>
  );
}
