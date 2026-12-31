import { useLocalSearchParams, useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { sheets } from "../chat/look";
import { Toggle } from "../chat/Toggle";
import { iconOf } from "../entries/filter";
import {
  FormCard,
  FormHead,
  FormScroll,
  LabeledInput,
  NoteBanner,
  PrimaryButton,
} from "../entries/Form";
import { entrySheets } from "../entries/look";
import { tick } from "../feel";
import type { VaultItem, VaultNote } from "../link/link";
import { ItemPage } from "../page/ItemPage";
import { useScheme } from "../theme";
import { words } from "../words";
import { LONGEST_LABEL, typedHosts } from "./filter";
import { vault } from ".";

type FormProps = {
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
};

function titleOf(item: VaultItem): string {
  return item.kind === "secret" ? item.name : item.site;
}

function removeItem(shown: VaultItem) {
  if (shown.kind === "secret") {
    vault.forgetSecret(shown.id, shown.name);
  } else {
    vault.unlinkSite(shown.id);
  }
}

export function VaultItemPage() {
  const { id: paramId = "" } = useLocalSearchParams<{ id?: string }>();
  const { list, icons, opened, saving } = useSyncExternalStore(
    vault.subscribe,
    vault.snapshot,
  );
  const id = opened ?? paramId;
  const item = list?.items.find((entry) => entry.id === id) ?? null;
  const note = list?.note?.item === id ? list.note : null;
  const secret = item?.kind === "secret";

  return (
    <ItemPage
      testID="vault-item-page"
      form
      title={item === null ? words.partVault : titleOf(item)}
      item={item}
      gone={{
        testID: "vault-gone",
        said: words.vaultGone,
        now: list !== null && item === null,
      }}
      removing={{
        testID: "vault-remove",
        label: secret ? words.vaultForget : words.vaultUnlink,
        ask: secret ? "forgetSecret" : "unlinkSite",
        run: removeItem,
      }}
      render={(shown, flat, away) => (
        <FormScroll flat={flat}>
          <FormHead
            of="vault"
            icon={shown.kind === "site" ? iconOf(icons, shown.host) : null}
            title={titleOf(shown)}
            under={
              shown.kind === "secret"
                ? `${shown.label}, ${shown.detail}`
                : shown.host
            }
          />
          <VaultForm
            item={shown}
            note={note}
            busy={saving === shown.id}
            away={away}
          />
        </FormScroll>
      )}
    />
  );
}

function VaultForm({
  item,
  note,
  busy,
  away,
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
}: FormProps & {
  readonly id: string;
  readonly name: string;
  readonly initialHosts: string;
  readonly initialUsername: string;
  readonly takesId: boolean;
}) {
  const router = useRouter();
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
      () => router.back(),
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
}: FormProps & {
  readonly id: string;
  readonly initialSite: string;
  readonly initialUsername: string;
  readonly initialTrusted: boolean;
  readonly canTrust: boolean;
}) {
  const router = useRouter();
  const scheme = useScheme();
  const styles = entrySheets[scheme];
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
    vault.changeSite(id, site, username, password, trusted, () =>
      router.back(),
    );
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
          <View style={styles.toggleRow}>
            <View style={styles.toggleText}>
              <Text style={styles.fieldLabel}>{words.vaultTrusted}</Text>
            </View>
            <Toggle
              id="vault-trusted-switch"
              label={words.vaultTrusted}
              on={trusted}
              onTurn={(next) => {
                if (!disabled) {
                  setTrusted(next);
                }
              }}
              styles={sheets[scheme]}
            />
          </View>
        ) : null}
      </FormCard>
      <NoteBanner testID="vault-edit-note" note={note} />
      <PrimaryButton
        testID="vault-save"
        label={words.vaultSave}
        disabled={disabled}
        onPress={save}
      />
    </>
  );
}
