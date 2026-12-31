import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { FormCard, NoteBanner } from "../entries/Form";
import { entrySheets } from "../entries/look";
import type {
  ConnectorItem,
  ConnectorList,
  ConnectorNote,
  SettingsOption,
} from "../link/link";
import { useScheme } from "../theme";
import { words } from "../words";
import { AskPicker, McpForm, StatusBanner } from "./ConnectorForm";
import { connectors } from ".";

type EditProps<Kind extends ConnectorItem["kind"]> = {
  readonly item: Extract<ConnectorItem, { readonly kind: Kind }>;
  readonly options: readonly SettingsOption[];
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
};

export function Editor({
  list,
  item,
  note,
  busy,
  away,
  onDone,
  onCancel = null,
}: {
  readonly list: ConnectorList | null;
  readonly item: ConnectorItem;
  readonly note: ConnectorNote | null;
  readonly busy: boolean;
  readonly away: boolean;
  readonly onDone: () => void;
  readonly onCancel?: (() => void) | null;
}) {
  if (item.kind === "mcp") {
    return (
      <McpEdit
        key={item.id}
        item={item}
        options={list?.mcpAsks ?? []}
        note={note}
        busy={busy}
        away={away}
        onDone={onDone}
        onCancel={onCancel}
      />
    );
  }
  if (item.kind === "script") {
    return (
      <ScriptEdit
        item={item}
        options={list?.scriptAsks ?? []}
        note={note}
        busy={busy}
        away={away}
      />
    );
  }
  return (
    <NoteBanner testID="connector-broken-status" note={{ text: item.status }} />
  );
}

function tokenPlaceholderOf(item: EditProps<"mcp">["item"]): string | null {
  if (!item.asksToken) {
    return null;
  }
  if (item.hasToken) {
    return words.secretKept;
  }
  return item.tokenPage === null ? words.optional : words.connectorToken;
}

function clientSecretPlaceholderOf(
  item: EditProps<"mcp">["item"],
): string | null {
  if (item.clientId === "") {
    return null;
  }
  return item.hasClientSecret ? words.secretKept : words.optional;
}

function McpEdit({
  item,
  options,
  note,
  busy,
  away,
  onDone,
  onCancel,
}: EditProps<"mcp"> & {
  readonly onDone: () => void;
  readonly onCancel: (() => void) | null;
}) {
  const picksKind = !item.multiPart && item.asksToken;
  return (
    <>
      <StatusBanner status={item.status} />
      <McpForm
        initialDraft={{
          name: item.name,
          byProgram: item.byProgram,
          address: item.address,
          program: item.program,
          args: item.args,
          token: "",
          clientId: item.clientId,
          clientSecret: "",
          ask: item.ask,
        }}
        picksKind={picksKind}
        hasWhere={!item.multiPart}
        tokenPlaceholder={tokenPlaceholderOf(item)}
        tokenPage={item.asksToken ? item.tokenPage : null}
        clientSecretPlaceholder={clientSecretPlaceholderOf(item)}
        options={options}
        askLabel={item.askLabel}
        note={note}
        busy={busy}
        away={away}
        saveLabel={words.connectorSave}
        onSave={(draft) =>
          connectors.changeMcp(item.id, { was: item.name, ...draft }, onDone)
        }
        onCancel={onCancel}
      />
    </>
  );
}

function ScriptEdit({ item, options, note, busy, away }: EditProps<"script">) {
  const styles = entrySheets[useScheme()];
  const hasInfo = item.description !== "" || item.hosts !== "";

  return (
    <>
      <StatusBanner status={item.status} />
      {hasInfo ? (
        <FormCard away={away}>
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
        </FormCard>
      ) : null}
      <AskPicker
        ask={item.ask}
        options={options}
        askLabel={item.askLabel}
        disabled={away || busy}
        away={away}
        onChoose={(next) => connectors.setScriptAsk(item.id, item.name, next)}
      />
      <NoteBanner testID="connector-edit-note" note={note} />
    </>
  );
}
