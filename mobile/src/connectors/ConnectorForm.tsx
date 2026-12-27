import { Ionicons } from "@expo/vector-icons";
import { Pressable, Text, TextInput, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL } from "../chat/look";
import { tick } from "../feel";
import type { ConnectorNote, ConnectorStatus } from "../link/link";
import { Group, LinkRow, PreviewRow } from "../page/Rows";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { shortUrl } from "./filter";
import type { ConnectorSheet } from "./look";

export function SearchField({
  testID,
  clearTestID,
  placeholder,
  query,
  onChange,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly clearTestID: string;
  readonly placeholder: string;
  readonly query: string;
  readonly onChange: (text: string) => void;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  return (
    <View style={styles.search}>
      <Ionicons name="search" size={ICON_SMALL} color={palette.muted} />
      <TextInput
        testID={testID}
        value={query}
        onChangeText={onChange}
        placeholder={placeholder}
        placeholderTextColor={palette.muted}
        returnKeyType="search"
        autoCapitalize="none"
        autoCorrect={false}
        style={styles.searchInput}
      />
      {query === "" ? null : (
        <Pressable
          testID={clearTestID}
          accessibilityRole="button"
          accessibilityLabel={words.cancel}
          onPress={() => onChange("")}
          style={styles.searchClear}
        >
          <Ionicons
            name="close-circle"
            size={ICON_SMALL}
            color={palette.muted}
          />
        </Pressable>
      )}
    </View>
  );
}

export function KindToggle({
  byProgram,
  disabled,
  onChange,
  styles,
}: {
  readonly byProgram: boolean;
  readonly disabled: boolean;
  readonly onChange: (next: boolean) => void;
  readonly styles: ConnectorSheet;
}) {
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{words.connectorKind}</Text>
      <View role="tablist" style={styles.segments}>
        <Pressable
          testID="connector-kind-address"
          role="tab"
          aria-selected={!byProgram}
          disabled={disabled}
          onPress={() => {
            tick();
            onChange(false);
          }}
          style={byProgram ? styles.segment : styles.segmentOn}
        >
          <Text style={byProgram ? styles.segmentText : styles.segmentOnText}>
            {words.connectorAddress}
          </Text>
        </Pressable>
        <Pressable
          testID="connector-kind-program"
          role="tab"
          aria-selected={byProgram}
          disabled={disabled}
          onPress={() => {
            tick();
            onChange(true);
          }}
          style={byProgram ? styles.segmentOn : styles.segment}
        >
          <Text style={byProgram ? styles.segmentOnText : styles.segmentText}>
            {words.connectorProgram}
          </Text>
        </Pressable>
      </View>
    </View>
  );
}

export function LabeledInput({
  testID,
  label,
  hint,
  value,
  placeholder,
  bad,
  secret,
  disabled,
  onChange,
  onSubmit,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly label: string;
  readonly hint?: string;
  readonly value: string;
  readonly placeholder: string;
  readonly bad: boolean;
  readonly secret?: boolean;
  readonly disabled: boolean;
  readonly onChange: (text: string) => void;
  readonly onSubmit?: () => void;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{label}</Text>
      <TextInput
        testID={testID}
        accessibilityLabel={label}
        value={value}
        onChangeText={onChange}
        editable={!disabled}
        secureTextEntry={secret === true}
        placeholder={placeholder}
        placeholderTextColor={palette.muted}
        autoCapitalize="none"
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

export function WhereFields({
  byProgram,
  address,
  program,
  args,
  bad,
  disabled,
  onAddress,
  onProgram,
  onArgs,
  styles,
  scheme,
}: {
  readonly byProgram: boolean;
  readonly address: string;
  readonly program: string;
  readonly args: string;
  readonly bad: boolean;
  readonly disabled: boolean;
  readonly onAddress: (text: string) => void;
  readonly onProgram: (text: string) => void;
  readonly onArgs: (text: string) => void;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  if (!byProgram) {
    return (
      <LabeledInput
        testID="connector-address-input"
        label={words.connectorAddress}
        value={address}
        placeholder={words.connectorAddressExample}
        bad={bad}
        disabled={disabled}
        onChange={onAddress}
        styles={styles}
        scheme={scheme}
      />
    );
  }
  return (
    <>
      <LabeledInput
        testID="connector-program-input"
        label={words.connectorProgram}
        value={program}
        placeholder={words.connectorProgramExample}
        bad={bad}
        disabled={disabled}
        onChange={onProgram}
        styles={styles}
        scheme={scheme}
      />
      <LabeledInput
        testID="connector-args-input"
        label={words.connectorArgs}
        value={args}
        placeholder={words.connectorArgsExample}
        bad={false}
        disabled={disabled}
        onChange={onArgs}
        styles={styles}
        scheme={scheme}
      />
    </>
  );
}

export function TokenPageCard({
  tokenPage,
}: {
  readonly tokenPage: string | null;
}) {
  if (tokenPage === null || !tokenPage.startsWith("https://")) {
    return null;
  }
  return (
    <Group>
      <LinkRow
        testID="connector-token-page"
        label={words.connectorTokenPage}
        under={null}
        value={shortUrl(tokenPage)}
        url={tokenPage}
      />
    </Group>
  );
}

export function AskPickerCard({
  value,
  disabled,
  away,
  onOpen,
}: {
  readonly value: string;
  readonly disabled: boolean;
  readonly away: boolean;
  readonly onOpen: () => void;
}) {
  return (
    <Group away={away}>
      <PreviewRow
        testID="connector-ask-row"
        label={words.connectorAsk}
        under={null}
        value={value}
        onOpen={() => {
          if (!disabled) {
            onOpen();
          }
        }}
      />
    </Group>
  );
}

export function ConnectorNoteBanner({
  testID,
  note,
  styles,
}: {
  readonly testID: string;
  readonly note: ConnectorNote | null;
  readonly styles: ConnectorSheet;
}) {
  return note === null ? null : (
    <View testID={testID} style={styles.note}>
      <Text style={styles.noteText}>{keptTogether(note.text)}</Text>
    </View>
  );
}

export function ConnectorStatusBanner({
  status,
  styles,
}: {
  readonly status: ConnectorStatus | null;
  readonly styles: ConnectorSheet;
}) {
  if (status === null) {
    return null;
  }
  const danger = status.tone === "danger";
  return (
    <View
      testID="connector-status-banner"
      style={danger ? styles.note : styles.warnBanner}
    >
      <Text style={danger ? styles.noteText : styles.warnText}>
        {keptTogether(status.text)}
      </Text>
      {status.needsLogin ? (
        <Text testID="connector-login-on-pc" style={styles.warnSub}>
          {keptTogether(words.connectorLoginOnPc)}
        </Text>
      ) : null}
    </View>
  );
}

export function PrimaryButton({
  testID,
  label,
  disabled,
  onPress,
  styles,
}: {
  readonly testID: string;
  readonly label: string;
  readonly disabled: boolean;
  readonly onPress: () => void;
  readonly styles: ConnectorSheet;
}) {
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
