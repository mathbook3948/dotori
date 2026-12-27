import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { GlassButton } from "../chat/GlassButton";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import type { ConnectorItem, ConnectorList, SiteIcon } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyCard, EmptyPart } from "../page/Empty";
import { CHEVRON } from "../page/look";
import { connection } from "../pc";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import {
  ConnectorNoteBanner,
  PrimaryButton,
  SearchField,
} from "./ConnectorForm";
import { ConnectorMark } from "./ConnectorMark";
import { iconOf, shownConnectors } from "./filter";
import { connectorSheets, type ConnectorSheet } from "./look";
import { CONNECTOR_ADD, CONNECTOR_ITEM } from "./where";
import { connectors } from ".";

function rowSubtitle(item: ConnectorItem): string {
  if (item.kind === "mcp") {
    return item.location;
  }
  if (item.kind === "script") {
    return item.description !== "" ? item.description : item.hosts;
  }
  return "";
}

function rowIcon(
  icons: ReadonlyMap<string, SiteIcon>,
  item: ConnectorItem,
): SiteIcon | null {
  return item.kind === "mcp" ? iconOf(icons, item.icon) : null;
}

export function ConnectorsPage() {
  const scheme = useScheme();
  const styles = connectorSheets[scheme];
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
    <SafeAreaView
      testID="connectors"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.partConnectors}>
        {canAdd ? (
          <GlassButton
            testID="connector-add"
            label={words.connectorAdd}
            icon="add"
            scheme={scheme}
            onPress={openAdd}
          />
        ) : null}
      </PageHead>
      <Arrived
        value={list}
        render={(arrived, away) => (
          <Listed
            list={arrived}
            icons={icons}
            away={away}
            scheme={scheme}
            onAdd={openAdd}
          />
        )}
      />
    </SafeAreaView>
  );
}

function Listed({
  list,
  icons,
  away,
  scheme,
  onAdd,
}: {
  readonly list: ConnectorList;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly scheme: Scheme;
  readonly onAdd: () => void;
}) {
  const [query, setQuery] = useState("");
  const styles = connectorSheets[scheme];
  const pageNote =
    list.note !== null && list.note.item === null ? list.note : null;

  if (list.items.length === 0 && query === "") {
    return (
      <EmptyPart
        testID="connectors-empty"
        icon="extension-puzzle-outline"
        title={list.empty === "" ? words.nothingYet : list.empty}
        hint=""
      >
        <ConnectorNoteBanner
          testID="connectors-note"
          note={pageNote}
          styles={styles}
        />
        <View style={styles.emptyAction}>
          <PrimaryButton
            testID="connectors-empty-add"
            label={words.connectorAdd}
            disabled={away}
            onPress={onAdd}
            styles={styles}
          />
        </View>
      </EmptyPart>
    );
  }

  const items = shownConnectors(list.items, query);
  const noMatch = list.noMatch === "" ? words.nothingYet : list.noMatch;

  return (
    <View style={styles.listPage}>
      <View style={styles.header}>
        <SearchField
          testID="connectors-search"
          clearTestID="connectors-search-clear"
          placeholder={words.searchConnectors}
          query={query}
          onChange={setQuery}
          styles={styles}
          scheme={scheme}
        />
        <ConnectorNoteBanner
          testID="connectors-note"
          note={pageNote}
          styles={styles}
        />
      </View>
      <ConnectorListBody
        items={items}
        icons={icons}
        away={away}
        noMatch={noMatch}
        styles={styles}
        scheme={scheme}
      />
    </View>
  );
}

function ConnectorListBody({
  items,
  icons,
  away,
  noMatch,
  styles,
  scheme,
}: {
  readonly items: readonly ConnectorItem[];
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly noMatch: string;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  if (items.length === 0) {
    return <EmptyCard testID="connectors-no-match" said={noMatch} />;
  }
  return (
    <FlatList
      testID="connectors-rows"
      data={items}
      extraData={icons}
      keyExtractor={(item) => item.id}
      renderItem={({ item }) => (
        <ConnectorRow
          item={item}
          icon={rowIcon(icons, item)}
          styles={styles}
          scheme={scheme}
        />
      )}
      ItemSeparatorComponent={() => <View style={styles.seam} />}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      style={away ? styles.cardAway : styles.card}
    />
  );
}

function RowMeta({
  item,
  styles,
}: {
  readonly item: ConnectorItem;
  readonly styles: ConnectorSheet;
}) {
  if (item.kind === "broken") {
    return (
      <Text numberOfLines={2} style={styles.statusDanger}>
        {keptTogether(item.status)}
      </Text>
    );
  }
  if (item.status !== null) {
    return (
      <Text
        numberOfLines={2}
        style={
          item.status.tone === "danger"
            ? styles.statusDanger
            : styles.statusWarn
        }
      >
        {keptTogether(item.status.text)}
      </Text>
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
  styles,
  scheme,
}: {
  readonly item: ConnectorItem;
  readonly icon: SiteIcon | null;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const subtitle = rowSubtitle(item);

  function opened() {
    tick();
    connectors.open(item.id);
    router.navigate(CONNECTOR_ITEM);
  }

  return (
    <Pressable
      testID={`connector-item-${item.id}`}
      accessibilityRole="button"
      accessibilityLabel={item.name}
      onPress={opened}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <ConnectorMark label={item.name} icon={icon} styles={styles} />
      <View style={styles.main}>
        <Text numberOfLines={1} style={styles.name}>
          {item.name}
        </Text>
        {subtitle === "" ? null : (
          <Text numberOfLines={1} style={styles.sub}>
            {keptTogether(subtitle)}
          </Text>
        )}
        <RowMeta item={item} styles={styles} />
      </View>
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}
