import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { iconOf } from "../entries/filter";
import { NoteBanner } from "../entries/Form";
import { EntryList, EntryRow, SearchField } from "../entries/List";
import { entrySheets } from "../entries/look";
import type { SiteIcon, VaultItem, VaultList } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { Page } from "../page/Page";
import { useWide } from "../room";
import { useScheme } from "../theme";
import { words } from "../words";
import { shownVault } from "./filter";
import { VAULT_ITEM } from "./where";
import { VaultPane } from "./VaultPane";
import { vault } from ".";

export function VaultPage() {
  return useWide() ? <VaultPane initialOpen="" /> : <Narrow />;
}

function Narrow() {
  const { list, icons } = useSyncExternalStore(vault.subscribe, vault.snapshot);

  return (
    <Page testID="vault" title={words.partVault} aboveEdge>
      <Arrived
        value={list}
        render={(arrived, away) => (
          <Listed list={arrived} icons={icons} away={away} />
        )}
      />
    </Page>
  );
}

function Listed({
  list,
  icons,
  away,
}: {
  readonly list: VaultList;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
}) {
  const [query, setQuery] = useState("");
  const styles = entrySheets[useScheme()];
  const pageNote = list.note?.item === null ? list.note : null;

  if (list.items.length === 0 && query === "") {
    return (
      <EmptyPart
        testID="vault-empty"
        icon="lock-closed-outline"
        title={list.empty === "" ? words.nothingYet : list.empty}
        hint={list.about}
      >
        <NoteBanner testID="vault-note" note={pageNote} />
      </EmptyPart>
    );
  }

  return (
    <View style={styles.listPage}>
      <View style={styles.header}>
        <SearchField
          testID="vault-search"
          placeholder={words.searchVault}
          query={query}
          onChange={setQuery}
        />
        {list.about === "" ? null : (
          <Text testID="vault-about" style={styles.about}>
            {keptTogether(list.about)}
          </Text>
        )}
        <NoteBanner testID="vault-note" note={pageNote} />
      </View>
      <EntryList
        of="vault"
        items={shownVault(list.items, query)}
        icons={icons}
        away={away}
        noMatch={list.noMatch}
        render={(item) => (
          <VaultRow
            item={item}
            icon={item.kind === "site" ? iconOf(icons, item.host) : null}
          />
        )}
      />
    </View>
  );
}

function VaultRow({
  item,
  icon,
}: {
  readonly item: VaultItem;
  readonly icon: SiteIcon | null;
}) {
  const router = useRouter();
  const styles = entrySheets[useScheme()];
  const title = item.kind === "secret" ? item.name : item.site;
  const host = item.kind === "secret" ? item.hosts.join(", ") : item.host;
  const account = item.kind === "secret" ? item.label : item.account;
  const trusted = item.kind === "site" && item.trusted;

  return (
    <EntryRow
      testID={`vault-item-${item.id}`}
      name={title}
      of="vault"
      icon={icon}
      onOpen={() => {
        vault.open(item.id);
        router.navigate(VAULT_ITEM);
      }}
    >
      <Text numberOfLines={1} style={styles.sub}>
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
    </EntryRow>
  );
}
