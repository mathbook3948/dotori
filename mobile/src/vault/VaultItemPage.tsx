import { useLocalSearchParams, useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Pressable, ScrollView, Text, TextInput, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import { GlassButton } from "../chat/GlassButton";
import { keptTogether } from "../chat/keep";
import { sheets } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Toggle } from "../chat/Toggle";
import { lift, tick } from "../feel";
import type { SiteIcon, VaultField, VaultItem, VaultNote } from "../link/link";
import { Arrived } from "../page/Arrived";
import { Confirm } from "../page/Confirm";
import { EmptyCard } from "../page/Empty";
import { useHeadRoom, useListEnd } from "../page/end";
import { palettes, placed, spacing, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { iconOf, LONGEST_LABEL, typedHosts } from "./filter";
import { vaultSheets, type VaultSheet } from "./look";
import { VaultMark } from "./VaultMark";
import { vault } from ".";

function titleOf(item: VaultItem | null): string {
  if (item === null) {
    return words.partVault;
  }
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
  const scheme = useScheme();
  const styles = vaultSheets[scheme];
  const { list, icons, opened, saving } = useSyncExternalStore(
    vault.subscribe,
    vault.snapshot,
  );
  const [asking, setAsking] = useState(false);
  const router = useRouter();
  const id = opened ?? paramId;
  const item = list?.items.find((entry) => entry.id === id) ?? null;
  const note = list?.note?.item === id ? list.note : null;
  const secret = item?.kind === "secret";
  const gone = list !== null && item === null;

  function ask() {
    lift();
    setAsking(true);
  }

  function remove(shown: VaultItem) {
    removeItem(shown);
    router.back();
  }

  return (
    <SafeAreaView
      testID="vault-item-page"
      edges={["top"]}
      style={styles.screen}
    >
      <PageHead title={titleOf(item)}>
        {item === null ? null : (
          <GlassButton
            testID="vault-remove"
            label={secret ? words.vaultForget : words.vaultUnlink}
            icon="trash-outline"
            scheme={scheme}
            onPress={ask}
          />
        )}
      </PageHead>
      {asking && item !== null ? (
        <Confirm
          testID="vault-remove"
          ask={secret ? words.asks.forgetSecret : words.asks.unlinkSite}
          onYes={() => remove(item)}
          onClose={() => setAsking(false)}
        />
      ) : null}
      <VaultItemBody
        gone={gone}
        item={item}
        icons={icons}
        note={note}
        saving={saving}
        asking={asking}
        scheme={scheme}
      />
    </SafeAreaView>
  );
}

function VaultItemBody({
  gone,
  item,
  icons,
  note,
  saving,
  asking,
  scheme,
}: {
  readonly gone: boolean;
  readonly item: VaultItem | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly note: VaultNote | null;
  readonly saving: string | null;
  readonly asking: boolean;
  readonly scheme: Scheme;
}) {
  if (gone) {
    return <EmptyCard testID="vault-gone" said={words.vaultGone} />;
  }
  return (
    <Arrived
      value={item}
      render={(arrived, away) => (
        <Editor
          item={arrived}
          icon={arrived.kind === "site" ? iconOf(icons, arrived.host) : null}
          note={note}
          busy={saving === arrived.id}
          away={away}
          flat={asking}
          scheme={scheme}
        />
      )}
    />
  );
}

function VaultForm({
  item,
  note,
  busy,
  away,
  styles,
  scheme,
}: {
  readonly item: VaultItem;
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  if (item.kind === "secret") {
    return (
      <SecretForm
        key={item.id}
        id={item.id}
        name={item.name}
        initialHosts={item.hosts.join(", ")}
        note={note}
        busy={busy}
        away={away}
        styles={styles}
        scheme={scheme}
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
      styles={styles}
      scheme={scheme}
    />
  );
}

function Editor({
  item,
  icon,
  note,
  busy,
  away,
  flat,
  scheme,
}: {
  readonly item: VaultItem;
  readonly icon: SiteIcon | null;
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly flat: boolean;
  readonly scheme: Scheme;
}) {
  const styles = vaultSheets[scheme];
  const end = useListEnd();
  const { room, lift: headLift } = useHeadRoom(!flat);
  const subtitle =
    item.kind === "secret" ? `${item.label}, ${item.detail}` : item.host;
  const title = item.kind === "secret" ? item.name : item.site;

  return (
    <KeyboardAvoidingView behavior="padding" style={styles.sheetRoot}>
      <ScrollView
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="interactive"
        style={placed({ marginTop: headLift })}
        contentContainerStyle={[
          styles.body,
          placed({ paddingTop: room + spacing.sm, paddingBottom: end }),
        ]}
      >
        <View style={styles.itemHead}>
          <VaultMark label={title} icon={icon} styles={styles} />
          <View style={styles.main}>
            <Text numberOfLines={1} style={styles.itemTitle}>
              {title}
            </Text>
            <Text numberOfLines={1} style={styles.host}>
              {keptTogether(subtitle)}
            </Text>
          </View>
        </View>
        <VaultForm
          item={item}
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

function NoteBanner({
  note,
  styles,
}: {
  readonly note: VaultNote | null;
  readonly styles: VaultSheet;
}) {
  return note === null ? null : (
    <View testID="vault-edit-note" style={styles.note}>
      <Text style={styles.noteText}>{keptTogether(note.text)}</Text>
    </View>
  );
}

function SaveButton({
  disabled,
  onPress,
  styles,
}: {
  readonly disabled: boolean;
  readonly onPress: () => void;
  readonly styles: VaultSheet;
}) {
  return (
    <Pressable
      testID="vault-save"
      accessibilityRole="button"
      accessibilityLabel={words.vaultSave}
      disabled={disabled}
      onPress={onPress}
      style={disabled ? styles.saveOff : styles.save}
    >
      <Text style={disabled ? styles.saveOffText : styles.saveText}>
        {words.vaultSave}
      </Text>
    </Pressable>
  );
}

function badField(note: VaultNote | null, field: VaultField): boolean {
  return note?.field === field;
}

function SecretForm({
  id,
  name,
  initialHosts,
  note,
  busy,
  away,
  styles,
  scheme,
}: {
  readonly id: string;
  readonly name: string;
  readonly initialHosts: string;
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const [hosts, setHosts] = useState(initialHosts);
  const [value, setValue] = useState("");
  const disabled = away || busy;

  function save() {
    if (disabled) {
      return;
    }
    tick();
    vault.changeSecret(id, name, typedHosts(hosts), value, () => {
      router.back();
    });
  }

  return (
    <>
      <View style={away ? styles.formCardAway : styles.formCard}>
        <View style={styles.field}>
          <Text style={styles.fieldLabel}>{words.vaultHosts}</Text>
          <TextInput
            testID="vault-hosts-input"
            accessibilityLabel={words.vaultHosts}
            value={hosts}
            onChangeText={setHosts}
            editable={!disabled}
            placeholder={words.vaultHostsExample}
            placeholderTextColor={palette.muted}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="next"
            style={badField(note, "hosts") ? styles.inputBad : styles.input}
          />
        </View>
        <View style={styles.field}>
          <Text style={styles.fieldLabel}>{words.vaultToken}</Text>
          <TextInput
            testID="vault-value-input"
            accessibilityLabel={words.vaultToken}
            value={value}
            onChangeText={setValue}
            editable={!disabled}
            secureTextEntry
            placeholder={words.secretKept}
            placeholderTextColor={palette.muted}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="done"
            onSubmitEditing={save}
            style={badField(note, "value") ? styles.inputBad : styles.input}
          />
        </View>
      </View>
      <NoteBanner note={note} styles={styles} />
      <SaveButton disabled={disabled} onPress={save} styles={styles} />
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
  styles,
  scheme,
}: {
  readonly id: string;
  readonly initialSite: string;
  readonly initialUsername: string;
  readonly initialTrusted: boolean;
  readonly canTrust: boolean;
  readonly note: VaultNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const chatStyles = sheets[scheme];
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
    vault.changeSite(id, site, username, password, trusted, () => {
      router.back();
    });
  }

  return (
    <>
      <View style={away ? styles.formCardAway : styles.formCard}>
        <View style={styles.field}>
          <Text style={styles.fieldLabel}>{words.vaultName}</Text>
          <TextInput
            testID="vault-site-input"
            accessibilityLabel={words.vaultName}
            value={site}
            onChangeText={setSite}
            editable={!disabled}
            maxLength={LONGEST_LABEL}
            autoCorrect={false}
            returnKeyType="next"
            style={badField(note, "label") ? styles.inputBad : styles.input}
          />
        </View>
        <View style={styles.field}>
          <Text style={styles.fieldLabel}>{words.loginName}</Text>
          <TextInput
            testID="vault-id-input"
            accessibilityLabel={words.loginName}
            value={username}
            onChangeText={setUsername}
            editable={!disabled}
            placeholder={words.vaultNoId}
            placeholderTextColor={palette.muted}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="next"
            style={badField(note, "id") ? styles.inputBad : styles.input}
          />
        </View>
        <View style={styles.field}>
          <Text style={styles.fieldLabel}>{words.loginSecret}</Text>
          <TextInput
            testID="vault-password-input"
            accessibilityLabel={words.loginSecret}
            value={password}
            onChangeText={setPassword}
            editable={!disabled}
            secureTextEntry
            placeholder={words.secretKept}
            placeholderTextColor={palette.muted}
            autoCapitalize="none"
            autoCorrect={false}
            returnKeyType="done"
            onSubmitEditing={save}
            style={styles.input}
          />
        </View>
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
              styles={chatStyles}
            />
          </View>
        ) : null}
      </View>
      <NoteBanner note={note} styles={styles} />
      <SaveButton disabled={disabled} onPress={save} styles={styles} />
    </>
  );
}
