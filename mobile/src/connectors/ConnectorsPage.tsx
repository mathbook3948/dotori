import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { iconOf } from "../entries/filter";
import { NoteBanner, PrimaryButton } from "../entries/Form";
import { EntryList, EntryRow, SearchField } from "../entries/List";
import { entrySheets } from "../entries/look";
import { tick } from "../feel";
import type { ConnectorItem, ConnectorList, SiteIcon } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { Page } from "../page/Page";
import { connection } from "../pc";
import { useScheme } from "../theme";
import { words } from "../words";
import { shownConnectors } from "./filter";
import { CONNECTOR_ADD, CONNECTOR_ITEM } from "./where";
import { ConnectorsPane } from "./ConnectorsPane";
import { connectors } from ".";
import { useWide } from "../room";

function rowSubtitle(item: ConnectorItem): string {
  if (item.kind === "mcp") {
    return item.location;
  }
  if (item.kind === "script") {
    return item.description !== "" ? item.description : item.hosts;
  }
  return "";
}

export function ConnectorsPage() {
  return useWide() ? <ConnectorsPane initialOpen="" /> : <Narrow />;
}

function Narrow() {
  const router = useRouter();
  const { list, icons } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const { phase } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const canAdd = list !== null && phase === "open";

  function openAdd() {
    tick();
    connectors.openAdd();
    router.navigate(CONNECTOR_ADD);
  }

  return (
    <Page
      testID="connectors"
      title={words.partConnectors}
      aboveEdge
      side={
        canAdd
          ? {
              testID: "connector-add",
              label: words.connectorAdd,
              icon: "add",
              onPress: openAdd,
            }
          : null
      }
    >
      <Arrived
        value={list}
        render={(arrived, away) => (
          <Listed list={arrived} icons={icons} away={away} onAdd={openAdd} />
        )}
      />
    </Page>
  );
}

function Listed({
  list,
  icons,
  away,
  onAdd,
}: {
  readonly list: ConnectorList;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly onAdd: () => void;
}) {
  const [query, setQuery] = useState("");
  const styles = entrySheets[useScheme()];
  const pageNote = list.note?.item === null ? list.note : null;

  if (list.items.length === 0 && query === "") {
    return (
      <EmptyPart
        testID="connectors-empty"
        icon="extension-puzzle-outline"
        title={list.empty === "" ? words.nothingYet : list.empty}
        hint=""
      >
        <NoteBanner testID="connectors-note" note={pageNote} />
        <View style={styles.emptyAction}>
          <PrimaryButton
            testID="connectors-empty-add"
            label={words.connectorAdd}
            disabled={away}
            onPress={onAdd}
          />
        </View>
      </EmptyPart>
    );
  }

  return (
    <View style={styles.listPage}>
      <View style={styles.header}>
        <SearchField
          testID="connectors-search"
          placeholder={words.searchConnectors}
          query={query}
          onChange={setQuery}
        />
        <NoteBanner testID="connectors-note" note={pageNote} />
      </View>
      <EntryList
        of="connectors"
        items={shownConnectors(list.items, query)}
        icons={icons}
        away={away}
        noMatch={list.noMatch}
        render={(item) => (
          <ConnectorRow
            item={item}
            icon={item.kind === "mcp" ? iconOf(icons, item.icon) : null}
          />
        )}
      />
    </View>
  );
}

function RowStatus({
  text,
  danger,
}: {
  readonly text: string;
  readonly danger: boolean;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <Text
      numberOfLines={2}
      style={danger ? styles.statusDanger : styles.statusWarn}
    >
      {keptTogether(text)}
    </Text>
  );
}

function RowMeta({ item }: { readonly item: ConnectorItem }) {
  const styles = entrySheets[useScheme()];
  if (item.kind === "broken") {
    return <RowStatus text={item.status} danger />;
  }
  if (item.status !== null) {
    return (
      <RowStatus
        text={item.status.text}
        danger={item.status.tone === "danger"}
      />
    );
  }
  return (
    <Text numberOfLines={1} style={styles.meta}>
      {keptTogether(item.askLabel)}
    </Text>
  );
}

function ConnectorRow({
  item,
  icon,
}: {
  readonly item: ConnectorItem;
  readonly icon: SiteIcon | null;
}) {
  const router = useRouter();
  const styles = entrySheets[useScheme()];
  const subtitle = rowSubtitle(item);

  return (
    <EntryRow
      testID={`connector-item-${item.id}`}
      name={item.name}
      of="connector"
      icon={icon}
      onOpen={() => {
        connectors.open(item.id);
        router.navigate(CONNECTOR_ITEM);
      }}
    >
      {subtitle === "" ? null : (
        <Text numberOfLines={1} style={styles.sub}>
          {keptTogether(subtitle)}
        </Text>
      )}
      <RowMeta item={item} />
    </EntryRow>
  );
}
