import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import {
  FormCard,
  LabeledInput,
  NoteBanner,
  PrimaryButton,
} from "../entries/Form";
import { entrySheets } from "../entries/look";
import { tick } from "../feel";
import type {
  ConnectorNote,
  ConnectorStatus,
  SettingsOption,
} from "../link/link";
import { ChoiceSheet } from "../page/ChoiceSheet";
import { Group, LinkRow, PreviewRow } from "../page/Rows";
import { useScheme } from "../theme";
import { words } from "../words";
import { shortUrl } from "./filter";

export type Draft = {
  readonly name: string;
  readonly byProgram: boolean;
  readonly address: string;
  readonly program: string;
  readonly args: string;
  readonly token: string;
  readonly clientId: string;
  readonly clientSecret: string;
  readonly ask: string;
};

type Change = (change: Partial<Draft>) => void;

export function McpForm({
  initialDraft,
  picksKind,
  hasWhere,
  tokenPlaceholder,
  tokenPage,
  clientSecretPlaceholder,
  options,
  askLabel,
  note,
  busy,
  away,
  saveLabel,
  onSave,
}: {
  readonly initialDraft: Draft;
  readonly picksKind: boolean;
  readonly hasWhere: boolean;
  readonly tokenPlaceholder: string | null;
  readonly tokenPage: string | null;
  readonly clientSecretPlaceholder: string | null;
  readonly options: readonly SettingsOption[];
  readonly askLabel: string | null;
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly saveLabel: string;
  readonly onSave: (draft: Draft) => void;
}) {
  const [draft, setDraft] = useState(initialDraft);
  const disabled = away || busy;

  function change(changed: Partial<Draft>) {
    setDraft((was) => ({ ...was, ...changed }));
  }

  function save() {
    if (disabled) {
      return;
    }
    tick();
    onSave(draft);
  }

  return (
    <>
      <FormCard away={away}>
        <LabeledInput
          testID="connector-name-input"
          label={words.connectorName}
          hint={words.connectorNameHint}
          value={draft.name}
          placeholder={words.connectorName}
          bad={note?.field === "name"}
          disabled={disabled}
          onChangeText={(name) => change({ name })}
        />
        {picksKind ? (
          <KindToggle
            byProgram={draft.byProgram}
            disabled={disabled}
            onChange={(byProgram) => change({ byProgram })}
          />
        ) : null}
        {hasWhere ? (
          <WhereFields
            draft={draft}
            bad={note?.field === "where"}
            disabled={disabled}
            onChange={change}
          />
        ) : null}
        {tokenPlaceholder === null ? null : (
          <LabeledInput
            testID="connector-token-input"
            label={words.connectorToken}
            value={draft.token}
            placeholder={tokenPlaceholder}
            bad={note?.field === "token"}
            secureTextEntry
            disabled={disabled}
            onChangeText={(token) => change({ token })}
            onSubmit={save}
          />
        )}
        {clientSecretPlaceholder === null ? null : (
          <ClientFields
            draft={draft}
            secretPlaceholder={clientSecretPlaceholder}
            bad={note?.field === "client"}
            disabled={disabled}
            onChange={change}
          />
        )}
      </FormCard>
      <TokenPageCard tokenPage={tokenPage} />
      <AskPicker
        ask={draft.ask}
        options={options}
        askLabel={askLabel ?? draft.ask}
        disabled={disabled}
        away={away}
        onChoose={(ask) => change({ ask })}
      />
      <NoteBanner testID="connector-edit-note" note={note} />
      <PrimaryButton
        testID="connector-save"
        label={saveLabel}
        disabled={disabled}
        onPress={save}
      />
    </>
  );
}

function KindToggle({
  byProgram,
  disabled,
  onChange,
}: {
  readonly byProgram: boolean;
  readonly disabled: boolean;
  readonly onChange: (next: boolean) => void;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <View style={styles.field}>
      <Text style={styles.fieldLabel}>{words.connectorKind}</Text>
      <View role="tablist" style={styles.segments}>
        <Kind
          testID="connector-kind-address"
          label={words.connectorAddress}
          on={!byProgram}
          disabled={disabled}
          onPick={() => onChange(false)}
        />
        <Kind
          testID="connector-kind-program"
          label={words.connectorProgram}
          on={byProgram}
          disabled={disabled}
          onPick={() => onChange(true)}
        />
      </View>
    </View>
  );
}

function Kind({
  testID,
  label,
  on,
  disabled,
  onPick,
}: {
  readonly testID: string;
  readonly label: string;
  readonly on: boolean;
  readonly disabled: boolean;
  readonly onPick: () => void;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <Pressable
      testID={testID}
      role="tab"
      aria-selected={on}
      disabled={disabled}
      onPress={() => {
        tick();
        onPick();
      }}
      style={on ? styles.segmentOn : styles.segment}
    >
      <Text style={on ? styles.segmentOnText : styles.segmentText}>
        {label}
      </Text>
    </Pressable>
  );
}

function WhereFields({
  draft,
  bad,
  disabled,
  onChange,
}: {
  readonly draft: Draft;
  readonly bad: boolean;
  readonly disabled: boolean;
  readonly onChange: Change;
}) {
  if (!draft.byProgram) {
    return (
      <LabeledInput
        testID="connector-address-input"
        label={words.connectorAddress}
        value={draft.address}
        placeholder={words.connectorAddressExample}
        bad={bad}
        disabled={disabled}
        onChangeText={(address) => onChange({ address })}
      />
    );
  }
  return (
    <>
      <LabeledInput
        testID="connector-program-input"
        label={words.connectorProgram}
        value={draft.program}
        placeholder={words.connectorProgramExample}
        bad={bad}
        disabled={disabled}
        onChangeText={(program) => onChange({ program })}
      />
      <LabeledInput
        testID="connector-args-input"
        label={words.connectorArgs}
        value={draft.args}
        placeholder={words.connectorArgsExample}
        disabled={disabled}
        onChangeText={(args) => onChange({ args })}
      />
    </>
  );
}

function ClientFields({
  draft,
  secretPlaceholder,
  bad,
  disabled,
  onChange,
}: {
  readonly draft: Draft;
  readonly secretPlaceholder: string;
  readonly bad: boolean;
  readonly disabled: boolean;
  readonly onChange: Change;
}) {
  return (
    <>
      <LabeledInput
        testID="connector-client-id-input"
        label={words.connectorClientId}
        value={draft.clientId}
        placeholder={words.connectorClientId}
        bad={bad}
        disabled={disabled}
        onChangeText={(clientId) => onChange({ clientId })}
      />
      <LabeledInput
        testID="connector-client-secret-input"
        label={words.connectorClientSecret}
        value={draft.clientSecret}
        placeholder={secretPlaceholder}
        secureTextEntry
        disabled={disabled}
        onChangeText={(clientSecret) => onChange({ clientSecret })}
      />
    </>
  );
}

function TokenPageCard({ tokenPage }: { readonly tokenPage: string | null }) {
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

export function AskPicker({
  ask,
  options,
  askLabel,
  disabled,
  away,
  onChoose,
}: {
  readonly ask: string;
  readonly options: readonly SettingsOption[];
  readonly askLabel: string;
  readonly disabled: boolean;
  readonly away: boolean;
  readonly onChoose: (ask: string) => void;
}) {
  const [picking, setPicking] = useState(false);
  return (
    <>
      <Group away={away}>
        <PreviewRow
          testID="connector-ask-row"
          label={words.connectorAsk}
          under={null}
          value={options.find((option) => option.id === ask)?.label ?? askLabel}
          onOpen={() => {
            if (!disabled) {
              setPicking(true);
            }
          }}
        />
      </Group>
      {picking ? (
        <ChoiceSheet
          of="connector-ask"
          title={words.connectorAsk}
          chosen={ask}
          options={options}
          onChoose={onChoose}
          onClose={() => setPicking(false)}
        />
      ) : null}
    </>
  );
}

export function StatusBanner({
  status,
}: {
  readonly status: ConnectorStatus | null;
}) {
  const styles = entrySheets[useScheme()];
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
