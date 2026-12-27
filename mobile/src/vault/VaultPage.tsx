import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import type { SiteIcon, VaultItem, VaultList } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyCard, EmptyPart } from "../page/Empty";
import { CHEVRON } from "../page/look";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { iconOf, shownVault } from "./filter";
import { vaultSheets, type VaultSheet } from "./look";
import { VaultMark } from "./VaultMark";
import { VAULT_ITEM } from "./where";
import { vault } from ".";

export function VaultPage() {
  const scheme = useScheme();
  const styles = vaultSheets[scheme];
  const { list, icons } = useSyncExternalStore(vault.subscribe, vault.snapshot);

  return (
    <SafeAreaView
      testID="vault"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.partVault} />
      <Arrived
        value={list}
        render={(arrived, away) => (
          <Listed list={arrived} icons={icons} away={away} scheme={scheme} />
        )}
      />
    </SafeAreaView>
  );
}

function Search({
  query,
  onChange,
  styles,
  scheme,
}: {
  readonly query: string;
  readonly onChange: (text: string) => void;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  return (
    <View style={styles.search}>
      <Ionicons name="search" size={ICON_SMALL} color={palette.muted} />
      <TextInput
        testID="vault-search"
        value={query}
        onChangeText={onChange}
        placeholder={words.searchVault}
        placeholderTextColor={palette.muted}
        returnKeyType="search"
        autoCapitalize="none"
        autoCorrect={false}
        style={styles.searchInput}
      />
      {query === "" ? null : (
        <Pressable
          testID="vault-search-clear"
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

function VaultNoteBanner({
  text,
  styles,
}: {
  readonly text: string | null;
  readonly styles: VaultSheet;
}) {
  return text === null ? null : (
    <View testID="vault-note" style={styles.note}>
      <Text style={styles.noteText}>{keptTogether(text)}</Text>
    </View>
  );
}

function Listed({
  list,
  icons,
  away,
  scheme,
}: {
  readonly list: VaultList;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly scheme: Scheme;
}) {
  const [query, setQuery] = useState("");
  const styles = vaultSheets[scheme];
  const pageNote =
    list.note !== null && list.note.item === null ? list.note.text : null;

  if (list.items.length === 0 && query === "") {
    return (
      <EmptyPart
        testID="vault-empty"
        icon="lock-closed-outline"
        title={list.empty === "" ? words.nothingYet : list.empty}
        hint={list.about}
      >
        <VaultNoteBanner text={pageNote} styles={styles} />
      </EmptyPart>
    );
  }

  const items = shownVault(list.items, query);
  const noMatch = list.noMatch === "" ? words.nothingYet : list.noMatch;

  return (
    <View style={styles.listPage}>
      <View style={styles.header}>
        <Search
          query={query}
          onChange={setQuery}
          styles={styles}
          scheme={scheme}
        />
        {list.about === "" ? null : (
          <Text testID="vault-about" style={styles.about}>
            {keptTogether(list.about)}
          </Text>
        )}
        <VaultNoteBanner text={pageNote} styles={styles} />
      </View>
      <VaultListBody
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

function VaultListBody({
  items,
  icons,
  away,
  noMatch,
  styles,
  scheme,
}: {
  readonly items: readonly VaultItem[];
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly noMatch: string;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  if (items.length === 0) {
    return <EmptyCard testID="vault-no-match" said={noMatch} />;
  }
  return (
    <FlatList
      testID="vault-rows"
      data={items}
      extraData={icons}
      keyExtractor={(item) => item.id}
      renderItem={({ item }) => (
        <VaultRow
          item={item}
          icon={item.kind === "site" ? iconOf(icons, item.host) : null}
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

function VaultRow({
  item,
  icon,
  styles,
  scheme,
}: {
  readonly item: VaultItem;
  readonly icon: SiteIcon | null;
  readonly styles: VaultSheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const title = item.kind === "secret" ? item.name : item.site;
  const host = item.kind === "secret" ? item.hosts.join(", ") : item.host;
  const account = item.kind === "secret" ? item.label : item.account;
  const trusted = item.kind === "site" && item.trusted;

  function opened() {
    tick();
    vault.open(item.id);
    router.navigate(VAULT_ITEM);
  }

  return (
    <Pressable
      testID={`vault-item-${item.id}`}
      accessibilityRole="button"
      accessibilityLabel={title}
      onPress={opened}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <VaultMark label={title} icon={icon} styles={styles} />
      <View style={styles.main}>
        <Text numberOfLines={1} style={styles.name}>
          {title}
        </Text>
        <Text numberOfLines={1} style={styles.host}>
          {host}
        </Text>
        <View style={styles.accountRow}>
          <Text numberOfLines={1} style={styles.account}>
            {account}
          </Text>
          <Text
            numberOfLines={1}
            style={trusted ? styles.detailTrusted : styles.detail}
          >
            {keptTogether(item.detail)}
          </Text>
        </View>
      </View>
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}
