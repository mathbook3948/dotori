import { useLocalSearchParams, useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { ScrollView, Text, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import type {
  ConnectorList,
  ConnectorNote,
  ConnectorPreset,
  SettingsOption,
} from "../link/link";
import { Arrived } from "../page/Arrived";
import { useHeadRoom, useListEnd } from "../page/end";
import { placed, spacing, useScheme, type Scheme } from "../theme";
import { filled, words } from "../words";
import { AskSheet } from "./AskSheet";
import {
  AskPickerCard,
  ConnectorNoteBanner,
  KindToggle,
  LabeledInput,
  PrimaryButton,
  TokenPageCard,
  WhereFields,
} from "./ConnectorForm";
import { ConnectorMark } from "./ConnectorMark";
import { askLabelOf, badConnectorField } from "./filter";
import { connectorSheets, type ConnectorSheet } from "./look";
import { ADD_ITEM, CONNECTORS, OWN_PRESET } from "./where";
import { connectors } from ".";

const DEFAULT_ASK = "auto";

export function ConnectorFormPage() {
  const { preset: presetParam = OWN_PRESET } = useLocalSearchParams<{
    preset?: string;
  }>();
  const scheme = useScheme();
  const styles = connectorSheets[scheme];
  const { list, saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const preset =
    presetParam === OWN_PRESET
      ? null
      : (list?.presets.find((entry) => entry.id === presetParam) ?? null);
  const title =
    preset === null
      ? words.connectorOwn
      : filled(words.connectorAddNamed, { name: preset.title });
  const note = list?.note?.item === ADD_ITEM ? list.note : null;

  return (
    <SafeAreaView
      testID="connector-form-page"
      edges={["top"]}
      style={styles.screen}
    >
      <PageHead title={title} />
      <Arrived
        value={list}
        render={(arrived, away) => (
          <AddScroll
            list={arrived}
            preset={preset}
            note={note}
            busy={saving === ADD_ITEM}
            away={away}
            scheme={scheme}
          />
        )}
      />
    </SafeAreaView>
  );
}

const OWN_TARGET = { id: OWN_PRESET } as const;

function AddScroll({
  list,
  preset,
  note,
  busy,
  away,
  scheme,
}: {
  readonly list: ConnectorList;
  readonly preset: ConnectorPreset | null;
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly scheme: Scheme;
}) {
  const styles = connectorSheets[scheme];
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
  const target = preset ?? OWN_TARGET;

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
        {preset === null ? null : (
          <View style={styles.itemHead}>
            <ConnectorMark label={preset.title} icon={null} styles={styles} />
            <View style={styles.main}>
              <Text numberOfLines={1} style={styles.itemTitle}>
                {preset.title}
              </Text>
              <Text numberOfLines={2} style={styles.sub}>
                {keptTogether(preset.about)}
              </Text>
            </View>
          </View>
        )}
        <AddForm
          key={target.id}
          preset={preset}
          initialName={preset === null ? "" : preset.id}
          initialAddress={preset === null ? "" : preset.address}
          initialAsk={preset === null ? DEFAULT_ASK : preset.ask}
          options={list.mcpAsks}
          note={note}
          busy={busy}
          away={away}
          styles={styles}
          scheme={scheme}
        />
      </ScrollView>
    </KeyboardAvoidingView>
  );
}

function buildAddInput(
  preset: ConnectorPreset | null,
  name: string,
  byProgram: boolean,
  address: string,
  program: string,
  args: string,
  token: string,
  ask: string,
) {
  if (preset !== null) {
    return {
      preset: preset.id,
      name,
      byProgram: false,
      address,
      program: "",
      args: "",
      token,
      ask,
    };
  }
  return {
    preset: null,
    name,
    byProgram,
    address,
    program,
    args,
    token,
    ask,
  };
}

function addTokenPlaceholder(preset: ConnectorPreset | null): string {
  return preset !== null && !preset.pcOnly
    ? words.connectorToken
    : words.connectorOptional;
}

function AddForm({
  preset,
  initialName,
  initialAddress,
  initialAsk,
  options,
  note,
  busy,
  away,
  styles,
  scheme,
}: {
  readonly preset: ConnectorPreset | null;
  readonly initialName: string;
  readonly initialAddress: string;
  readonly initialAsk: string;
  readonly options: readonly SettingsOption[];
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const [name, setName] = useState(initialName);
  const [byProgram, setByProgram] = useState(false);
  const [address, setAddress] = useState(initialAddress);
  const [program, setProgram] = useState("");
  const [args, setArgs] = useState("");
  const [token, setToken] = useState("");
  const [ask, setAsk] = useState(initialAsk);
  const [pickingAsk, setPickingAsk] = useState(false);
  const disabled = away || busy;
  const custom = preset === null;
  const runsProgram = custom && byProgram;

  function submit() {
    if (disabled) {
      return;
    }
    tick();
    const input = buildAddInput(
      preset,
      name,
      byProgram,
      address,
      program,
      args,
      token,
      ask,
    );
    connectors.addMcp(input, () => {
      router.dismissTo(CONNECTORS);
    });
  }

  return (
    <>
      <View style={away ? styles.formCardAway : styles.formCard}>
        <LabeledInput
          testID="connector-name-input"
          label={words.connectorName}
          hint={words.connectorNameHint}
          value={name}
          placeholder={words.connectorName}
          bad={badConnectorField(note, "name")}
          disabled={disabled}
          onChange={setName}
          styles={styles}
          scheme={scheme}
        />
        {custom ? (
          <KindToggle
            byProgram={byProgram}
            disabled={disabled}
            onChange={setByProgram}
            styles={styles}
          />
        ) : null}
        <WhereFields
          byProgram={runsProgram}
          address={address}
          program={program}
          args={args}
          bad={badConnectorField(note, "where")}
          disabled={disabled}
          onAddress={setAddress}
          onProgram={setProgram}
          onArgs={setArgs}
          styles={styles}
          scheme={scheme}
        />
        <LabeledInput
          testID="connector-token-input"
          label={words.connectorToken}
          value={token}
          placeholder={addTokenPlaceholder(preset)}
          bad={badConnectorField(note, "token")}
          secret
          disabled={disabled}
          onChange={setToken}
          onSubmit={submit}
          styles={styles}
          scheme={scheme}
        />
      </View>
      <TokenPageCard tokenPage={preset?.tokenPage ?? null} />
      <AskPickerCard
        value={askLabelOf(options, ask, ask)}
        disabled={disabled}
        away={away}
        onOpen={() => setPickingAsk(true)}
      />
      <ConnectorNoteBanner
        testID="connector-edit-note"
        note={note}
        styles={styles}
      />
      <PrimaryButton
        testID="connector-save"
        label={words.connectorAddButton}
        disabled={disabled}
        onPress={submit}
        styles={styles}
      />
      {pickingAsk ? (
        <AskSheet
          chosen={ask}
          options={options}
          onChoose={setAsk}
          onClose={() => setPickingAsk(false)}
        />
      ) : null}
    </>
  );
}
