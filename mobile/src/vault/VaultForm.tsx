import { useState } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { Toggle } from "../chat/Toggle";
import {
  FormCard,
  LabeledInput,
  NoteBanner,
  PrimaryButton,
} from "../entries/Form";
import { entrySheets } from "../entries/look";
import { tick } from "../feel";
import type { VaultItem, VaultNote } from "../link/link";
import { FormRow } from "../page/Form";
import { useWide } from "../room";
import { useScheme } from "../theme";
import { words } from "../words";
import { LONGEST_LABEL, typedHosts } from "./filter";
import { vault } from ".";

type FormProps = {
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly onDone: () => void;
  readonly onCancel?: (() => void) | null;
};

export function VaultForm({
  item,
  note,
  busy,
  away,
  onDone,
  onCancel = null,
}: FormProps & { readonly item: VaultItem }) {
  if (item.kind === "secret") {
    return (
      <SecretForm
        key={item.id}
        id={item.id}
        name={item.name}
        initialHosts={item.hosts.join(", ")}
        initialUsername={item.username ?? ""}
        takesId={item.takesId}
        note={note}
        busy={busy}
        away={away}
        onDone={onDone}
        onCancel={onCancel}
      />
    );
  }
  return (
    <SiteForm
      key={item.id}
      id={item.id}
      initialSite={item.site}
      initialUsername={item.username ?? ""}
      initialTrusted={item.trusted}
      canTrust={item.trusted || item.canTrust}
      note={note}
      busy={busy}
      away={away}
      onDone={onDone}
      onCancel={onCancel}
    />
  );
}

function SecretForm({
  id,
  name,
  initialHosts,
  initialUsername,
  takesId,
  note,
  busy,
  away,
  onDone,
  onCancel = null,
}: FormProps & {
  readonly id: string;
  readonly name: string;
  readonly initialHosts: string;
  readonly initialUsername: string;
  readonly takesId: boolean;
}) {
  const [hosts, setHosts] = useState(initialHosts);
  const [username, setUsername] = useState(initialUsername);
  const [value, setValue] = useState("");
  const disabled = away || busy;

  function save() {
    if (disabled) {
      return;
    }
    tick();
    vault.changeSecret(
      id,
      name,
      typedHosts(hosts),
      takesId ? username : null,
      value,
      onDone,
    );
  }

  return (
    <>
      <FormCard away={away}>
        <LabeledInput
          testID="vault-hosts-input"
          label={words.vaultHosts}
          value={hosts}
          onChangeText={setHosts}
          placeholder={words.vaultHostsExample}
          bad={note?.field === "hosts"}
          disabled={disabled}
        />
        {takesId ? (
          <LabeledInput
            testID="vault-secret-id-input"
            label={words.loginName}
            value={username}
            onChangeText={setUsername}
            placeholder={words.optional}
            disabled={disabled}
          />
        ) : null}
        <LabeledInput
          testID="vault-value-input"
          label={words.vaultToken}
          value={value}
          onChangeText={setValue}
          secureTextEntry
          placeholder={words.secretKept}
          bad={note?.field === "value"}
          disabled={disabled}
          onSubmit={save}
        />
      </FormCard>
      <NoteBanner testID="vault-edit-note" note={note} />
      <PrimaryButton
        testID="vault-save"
        label={words.vaultSave}
        disabled={disabled}
        onPress={save}
        onCancel={onCancel}
      />
    </>
  );
}

function SiteForm({
  id,
  initialSite,
  initialUsername,
  initialTrusted,
  canTrust,
  note,
  busy,
  away,
  onDone,
  onCancel = null,
}: FormProps & {
  readonly id: string;
  readonly initialSite: string;
  readonly initialUsername: string;
  readonly initialTrusted: boolean;
  readonly canTrust: boolean;
}) {
  const [site, setSite] = useState(initialSite);
  const [username, setUsername] = useState(initialUsername);
  const [password, setPassword] = useState("");
  const [trusted, setTrusted] = useState(initialTrusted);
  const disabled = away || busy;

  function save() {
    if (disabled) {
      return;
    }
    tick();
    vault.changeSite(id, site, username, password, trusted, onDone);
  }

  return (
    <>
      <FormCard away={away}>
        <LabeledInput
          testID="vault-site-input"
          label={words.vaultName}
          value={site}
          onChangeText={setSite}
          maxLength={LONGEST_LABEL}
          autoCapitalize="sentences"
          bad={note?.field === "label"}
          disabled={disabled}
        />
        <LabeledInput
          testID="vault-id-input"
          label={words.loginName}
          value={username}
          onChangeText={setUsername}
          placeholder={words.vaultNoId}
          bad={note?.field === "id"}
          disabled={disabled}
        />
        <LabeledInput
          testID="vault-password-input"
          label={words.loginSecret}
          value={password}
          onChangeText={setPassword}
          secureTextEntry
          placeholder={words.secretKept}
          disabled={disabled}
          onSubmit={save}
        />
        {canTrust ? (
          <Trusts
            on={trusted}
            onTurn={(next) => {
              if (!disabled) {
                setTrusted(next);
              }
            }}
          />
        ) : null}
      </FormCard>
      <NoteBanner testID="vault-edit-note" note={note} />
      <PrimaryButton
        testID="vault-save"
        label={words.vaultSave}
        disabled={disabled}
        onPress={save}
        onCancel={onCancel}
      />
    </>
  );
}

function Trusts({
  on,
  onTurn,
}: {
  readonly on: boolean;
  readonly onTurn: (on: boolean) => void;
}) {
  const styles = entrySheets[useScheme()];
  const wide = useWide();
  const sheet = useSheet();
  return wide ? (
    <FormRow label={words.vaultTrusted} holds="control">
      <Toggle
        id="vault-trusted-switch"
        label={words.vaultTrusted}
        on={on}
        onTurn={onTurn}
        styles={sheet}
      />
    </FormRow>
  ) : (
    <View style={styles.toggleRow}>
      <View style={styles.toggleText}>
        <Text style={styles.fieldLabel}>{words.vaultTrusted}</Text>
      </View>
      <Toggle
        id="vault-trusted-switch"
        label={words.vaultTrusted}
        on={on}
        onTurn={onTurn}
        styles={sheet}
      />
    </View>
  );
}
