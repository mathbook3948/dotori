import { useLocalSearchParams, useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { ScrollView, Text, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import { GlassButton } from "../chat/GlassButton";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { lift, tick } from "../feel";
import type {
  ConnectorItem,
  ConnectorList,
  ConnectorNote,
  SettingsOption,
  SiteIcon,
} from "../link/link";
import { Arrived } from "../page/Arrived";
import { Confirm } from "../page/Confirm";
import { EmptyCard } from "../page/Empty";
import { useHeadRoom, useListEnd } from "../page/end";
import { placed, spacing, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { AskSheet } from "./AskSheet";
import {
  AskPickerCard,
  ConnectorNoteBanner,
  ConnectorStatusBanner,
  KindToggle,
  LabeledInput,
  PrimaryButton,
  TokenPageCard,
  WhereFields,
} from "./ConnectorForm";
import { ConnectorMark } from "./ConnectorMark";
import { askLabelOf, badConnectorField, iconOf } from "./filter";
import { connectorSheets, type ConnectorSheet } from "./look";
import { connectors } from ".";

type McpItem = Extract<ConnectorItem, { readonly kind: "mcp" }>;
type ScriptItem = Extract<ConnectorItem, { readonly kind: "script" }>;
type BrokenItem = Extract<ConnectorItem, { readonly kind: "broken" }>;

function removeItem(shown: ConnectorItem) {
  if (shown.kind === "mcp") {
    connectors.removeMcp(shown.id, shown.name);
  } else {
    connectors.removeScript(shown.id, shown.name);
  }
}

export function ConnectorItemPage() {
  const { id: paramId = "" } = useLocalSearchParams<{ id?: string }>();
  const scheme = useScheme();
  const styles = connectorSheets[scheme];
  const { list, icons, opened, saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const [asking, setAsking] = useState(false);
  const router = useRouter();
  const id = opened ?? paramId;
  const item = list?.items.find((entry) => entry.id === id) ?? null;
  const note = list?.note?.item === id ? list.note : null;
  const gone = list !== null && item === null;
  const showConfirm = asking && item !== null;

  function askRemove() {
    lift();
    setAsking(true);
  }

  function remove(shown: ConnectorItem) {
    removeItem(shown);
    router.back();
  }

  return (
    <SafeAreaView
      testID="connector-item-page"
      edges={["top"]}
      style={styles.screen}
    >
      <PageHead title={item === null ? words.partConnectors : item.name}>
        {item === null ? null : (
          <GlassButton
            testID="connector-remove"
            label={words.connectorRemove}
            icon="trash-outline"
            scheme={scheme}
            onPress={askRemove}
          />
        )}
      </PageHead>
      {showConfirm ? (
        <Confirm
          testID="connector-remove"
          ask={words.asks.removeConnector}
          onYes={() => remove(item)}
          onClose={() => setAsking(false)}
        />
      ) : null}
      <ConnectorItemBody
        gone={gone}
        list={list}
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

function ConnectorItemBody({
  gone,
  list,
  item,
  icons,
  note,
  saving,
  asking,
  scheme,
}: {
  readonly gone: boolean;
  readonly list: ConnectorList | null;
  readonly item: ConnectorItem | null;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly note: ConnectorNote | null;
  readonly saving: string | null;
  readonly asking: boolean;
  readonly scheme: Scheme;
}) {
  if (gone) {
    return <EmptyCard testID="connector-gone" said={words.connectorGone} />;
  }
  const resolved = list !== null && item !== null ? { list, item } : null;
  return (
    <Arrived
      value={resolved}
      render={(arrived, away) => (
        <Editor
          list={arrived.list}
          item={arrived.item}
          icon={
            arrived.item.kind === "mcp"
              ? iconOf(icons, arrived.item.icon)
              : null
          }
          note={note}
          busy={saving === arrived.item.id}
          away={away}
          flat={asking}
          scheme={scheme}
        />
      )}
    />
  );
}

function Editor({
  list,
  item,
  icon,
  note,
  busy,
  away,
  flat,
  scheme,
}: {
  readonly list: ConnectorList;
  readonly item: ConnectorItem;
  readonly icon: SiteIcon | null;
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly flat: boolean;
  readonly scheme: Scheme;
}) {
  const styles = connectorSheets[scheme];
  const end = useListEnd();
  const { room, lift: headLift } = useHeadRoom(!flat);
  const subtitle =
    item.kind === "mcp"
      ? item.location
      : item.kind === "script"
        ? item.hosts
        : "";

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
          <ConnectorMark label={item.name} icon={icon} styles={styles} />
          <View style={styles.main}>
            <Text numberOfLines={1} style={styles.itemTitle}>
              {item.name}
            </Text>
            {subtitle === "" ? null : (
              <Text numberOfLines={1} style={styles.sub}>
                {keptTogether(subtitle)}
              </Text>
            )}
          </View>
        </View>
        <ConnectorItemContent
          list={list}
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

function ConnectorItemContent({
  list,
  item,
  note,
  busy,
  away,
  styles,
  scheme,
}: {
  readonly list: ConnectorList;
  readonly item: ConnectorItem;
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  if (item.kind === "mcp") {
    return (
      <McpEditForm
        key={item.id}
        item={item}
        initialName={item.name}
        initialByProgram={item.byProgram}
        initialAddress={item.address}
        initialProgram={item.program}
        initialArgs={item.args}
        initialClientId={item.clientId}
        initialAsk={item.ask}
        options={list.mcpAsks}
        note={note}
        busy={busy}
        away={away}
        styles={styles}
        scheme={scheme}
      />
    );
  }
  if (item.kind === "script") {
    return (
      <ScriptEditView
        item={item}
        options={list.scriptAsks}
        note={note}
        busy={busy}
        away={away}
        styles={styles}
      />
    );
  }
  return <BrokenView item={item} styles={styles} />;
}

function McpClientFields({
  show,
  clientId,
  clientSecret,
  hasClientSecret,
  bad,
  disabled,
  onClientId,
  onClientSecret,
  styles,
  scheme,
}: {
  readonly show: boolean;
  readonly clientId: string;
  readonly clientSecret: string;
  readonly hasClientSecret: boolean;
  readonly bad: boolean;
  readonly disabled: boolean;
  readonly onClientId: (text: string) => void;
  readonly onClientSecret: (text: string) => void;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  if (!show) {
    return null;
  }
  return (
    <>
      <LabeledInput
        testID="connector-client-id-input"
        label={words.connectorClientId}
        value={clientId}
        placeholder={words.connectorClientId}
        bad={bad}
        disabled={disabled}
        onChange={onClientId}
        styles={styles}
        scheme={scheme}
      />
      <LabeledInput
        testID="connector-client-secret-input"
        label={words.connectorClientSecret}
        value={clientSecret}
        placeholder={
          hasClientSecret ? words.secretKept : words.connectorOptional
        }
        bad={false}
        secret
        disabled={disabled}
        onChange={onClientSecret}
        styles={styles}
        scheme={scheme}
      />
    </>
  );
}

function McpEditForm({
  item,
  initialName,
  initialByProgram,
  initialAddress,
  initialProgram,
  initialArgs,
  initialClientId,
  initialAsk,
  options,
  note,
  busy,
  away,
  styles,
  scheme,
}: {
  readonly item: McpItem;
  readonly initialName: string;
  readonly initialByProgram: boolean;
  readonly initialAddress: string;
  readonly initialProgram: string;
  readonly initialArgs: string;
  readonly initialClientId: string;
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
  const [byProgram, setByProgram] = useState(initialByProgram);
  const [address, setAddress] = useState(initialAddress);
  const [program, setProgram] = useState(initialProgram);
  const [args, setArgs] = useState(initialArgs);
  const [token, setToken] = useState("");
  const [clientId, setClientId] = useState(initialClientId);
  const [clientSecret, setClientSecret] = useState("");
  const [ask, setAsk] = useState(initialAsk);
  const [pickingAsk, setPickingAsk] = useState(false);
  const disabled = away || busy;
  const showKind = !item.multiPart && item.asksToken;
  const tokenPlaceholder = item.hasToken
    ? words.secretKept
    : item.tokenPage !== null
      ? words.connectorToken
      : words.connectorOptional;

  function save() {
    if (disabled) {
      return;
    }
    tick();
    connectors.changeMcp(
      item.id,
      {
        was: item.name,
        name,
        byProgram,
        address,
        program,
        args,
        token,
        clientId,
        clientSecret,
        ask,
      },
      () => {
        router.back();
      },
    );
  }

  return (
    <>
      <ConnectorStatusBanner status={item.status} styles={styles} />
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
        {showKind ? (
          <KindToggle
            byProgram={byProgram}
            disabled={disabled}
            onChange={setByProgram}
            styles={styles}
          />
        ) : null}
        {item.multiPart ? null : (
          <WhereFields
            byProgram={byProgram}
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
        )}
        {item.asksToken ? (
          <LabeledInput
            testID="connector-token-input"
            label={words.connectorToken}
            value={token}
            placeholder={tokenPlaceholder}
            bad={badConnectorField(note, "token")}
            secret
            disabled={disabled}
            onChange={setToken}
            onSubmit={save}
            styles={styles}
            scheme={scheme}
          />
        ) : null}
        <McpClientFields
          show={item.clientId !== ""}
          clientId={clientId}
          clientSecret={clientSecret}
          hasClientSecret={item.hasClientSecret}
          bad={badConnectorField(note, "client")}
          disabled={disabled}
          onClientId={setClientId}
          onClientSecret={setClientSecret}
          styles={styles}
          scheme={scheme}
        />
      </View>
      {item.asksToken ? <TokenPageCard tokenPage={item.tokenPage} /> : null}
      <AskPickerCard
        value={askLabelOf(options, ask, item.askLabel)}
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
        label={words.connectorSave}
        disabled={disabled}
        onPress={save}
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

function ScriptEditView({
  item,
  options,
  note,
  busy,
  away,
  styles,
}: {
  readonly item: ScriptItem;
  readonly options: readonly SettingsOption[];
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly styles: ConnectorSheet;
}) {
  const [pickingAsk, setPickingAsk] = useState(false);
  const disabled = away || busy;
  const hasInfo = item.description !== "" || item.hosts !== "";

  return (
    <>
      <ConnectorStatusBanner status={item.status} styles={styles} />
      {hasInfo ? (
        <View style={away ? styles.formCardAway : styles.formCard}>
          {item.description === "" ? null : (
            <View style={styles.field}>
              <Text style={styles.fieldLabel}>
                {words.connectorDescription}
              </Text>
              <Text style={styles.fieldValue}>
                {keptTogether(item.description)}
              </Text>
            </View>
          )}
          {item.hosts === "" ? null : (
            <View style={styles.field}>
              <Text style={styles.fieldLabel}>{words.connectorHosts}</Text>
              <Text style={styles.fieldValue}>{item.hosts}</Text>
            </View>
          )}
        </View>
      ) : null}
      <AskPickerCard
        value={askLabelOf(options, item.ask, item.askLabel)}
        disabled={disabled}
        away={away}
        onOpen={() => setPickingAsk(true)}
      />
      <ConnectorNoteBanner
        testID="connector-edit-note"
        note={note}
        styles={styles}
      />
      {pickingAsk ? (
        <AskSheet
          chosen={item.ask}
          options={options}
          onChoose={(next) => connectors.setScriptAsk(item.id, item.name, next)}
          onClose={() => setPickingAsk(false)}
        />
      ) : null}
    </>
  );
}

function BrokenView({
  item,
  styles,
}: {
  readonly item: BrokenItem;
  readonly styles: ConnectorSheet;
}) {
  return (
    <View testID="connector-broken-status" style={styles.note}>
      <Text style={styles.noteText}>{keptTogether(item.status)}</Text>
    </View>
  );
}
