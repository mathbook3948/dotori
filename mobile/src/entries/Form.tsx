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
import { useWide } from "../room";
import { palettes, placed, spacing, useScheme } from "../theme";
import { entrySheets } from "./look";
import { Mark, type MarkOf } from "./Mark";
import { WideButtons, WideFields, WideInput, WideNote } from "./WideForm";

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
  if (useWide()) {
    return <WideFields>{children}</WideFields>;
  }
  return (
    <View style={away ? styles.formCardAway : styles.formCard}>{children}</View>
  );
}

export type Labeled = Pick<
  TextInputProps,
  | "autoCapitalize"
  | "maxLength"
  | "onBlur"
  | "onChangeText"
  | "placeholder"
  | "secureTextEntry"
  | "testID"
  | "value"
> & {
  readonly label: string;
  readonly hint?: string | undefined;
  readonly bad?: boolean | undefined;
  readonly disabled: boolean;
  readonly onSubmit?: (() => void) | undefined;
};

export function LabeledInput(field: Labeled) {
  const wide = useWide();
  return wide ? (
    <WideInput
      testID={field.testID}
      label={field.label}
      hint={field.hint}
      bad={field.bad}
      disabled={field.disabled}
      onSubmit={field.onSubmit}
      value={field.value}
      onChangeText={field.onChangeText}
      placeholder={field.placeholder}
      secureTextEntry={field.secureTextEntry}
      maxLength={field.maxLength}
      autoCapitalize={field.autoCapitalize}
    />
  ) : (
    <StackedInput
      testID={field.testID}
      label={field.label}
      hint={field.hint}
      bad={field.bad}
      disabled={field.disabled}
      onSubmit={field.onSubmit}
      value={field.value}
      onChangeText={field.onChangeText}
      placeholder={field.placeholder}
      secureTextEntry={field.secureTextEntry}
      maxLength={field.maxLength}
      autoCapitalize={field.autoCapitalize}
    />
  );
}

function StackedInput({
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
}: Labeled) {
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
  const wide = useWide();
  if (note !== null && wide) {
    return <WideNote testID={testID} text={note.text} />;
  }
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
  onCancel = null,
}: {
  readonly testID: string;
  readonly label: string;
  readonly disabled: boolean;
  readonly onPress: () => void;
  readonly onCancel?: (() => void) | null;
}) {
  const styles = entrySheets[useScheme()];
  if (useWide()) {
    return (
      <WideButtons
        testID={testID}
        label={label}
        disabled={disabled}
        onPress={onPress}
        onCancel={onCancel}
      />
    );
  }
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
