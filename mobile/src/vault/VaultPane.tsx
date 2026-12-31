import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { iconOf } from "../entries/filter";
import { Mark } from "../entries/Mark";
import { WideEmpty, WideNote } from "../entries/WideForm";
import type { SiteIcon, VaultItem, VaultList, VaultNote } from "../link/link";
import { Arrived } from "../page/Arrived";
import { PaneAbout, PaneSearch, PaneTop } from "../page/Pane";
import {
  NamedCell,
  Table,
  TableLine,
  TableRow,
  type Column,
} from "../page/Table";
import {
  SettingsBody,
  SettingsHead,
  SettingsPane,
} from "../settings/SettingsPane";
import { words } from "../words";
import { shownVault } from "./filter";
import { VaultForm } from "./VaultForm";
import { removeItem } from "./remove";
import { vault } from ".";

type Icons = ReadonlyMap<string, SiteIcon>;

export function VaultPane({ initialOpen }: { readonly initialOpen: string }) {
  const { list, icons, saving } = useSyncExternalStore(
    vault.subscribe,
    vault.snapshot,
  );
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(initialOpen);

  function fold(id: string) {
    if (id === "") {
      vault.cancelPending();
    } else {
      vault.open(id);
    }
    setOpen(id);
  }

  return (
    <SettingsPane testID="vault" section="vault">
      <SettingsHead>
        <PaneTop title={words.partVault} closes={false} />
        <PaneAbout said={list?.about ?? ""} />
        {list === null || list.items.length === 0 ? null : (
          <PaneSearch
            testID="vault-search"
            value={query}
            placeholder={words.searchVault}
            onChange={setQuery}
          />
        )}
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={list}
          render={(arrived, away) => (
            <Listed
              list={arrived}
              items={shownVault(arrived.items, query)}
              icons={icons}
              open={open}
              saving={saving}
              away={away}
              onFold={fold}
            />
          )}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Listed({
  list,
  items,
  icons,
  open,
  saving,
  away,
  onFold,
}: {
  readonly list: VaultList;
  readonly items: readonly VaultItem[];
  readonly icons: Icons;
  readonly open: string;
  readonly saving: string | null;
  readonly away: boolean;
  readonly onFold: (id: string) => void;
}) {
  const columns: readonly Column[] = [
    { id: "site", name: words.vaultSite, cell: "tableHalf" },
    { id: "account", name: words.vaultAccount, cell: "tableRest" },
  ];
  if (list.items.length === 0) {
    return <WideEmpty testID="vault-empty" said={list.empty} />;
  }
  if (items.length === 0) {
    return <WideEmpty testID="vault-no-match" said={list.noMatch} />;
  }
  return (
    <View>
      <Table columns={columns} ends={2}>
        {items.map((item) => (
          <Item
            key={item.id}
            item={item}
            icon={item.kind === "site" ? iconOf(icons, item.host) : null}
            note={list.note?.item === item.id ? list.note : null}
            open={open === item.id}
            busy={saving === item.id}
            away={away}
            onFold={onFold}
          />
        ))}
      </Table>
      {list.note?.item === null ? (
        <WideNote testID="vault-note" text={list.note.text} />
      ) : null}
    </View>
  );
}

function Item({
  item,
  icon,
  note,
  open,
  busy,
  away,
  onFold,
}: {
  readonly item: VaultItem;
  readonly icon: SiteIcon | null;
  readonly note: VaultNote | null;
  readonly open: boolean;
  readonly busy: boolean;
  readonly away: boolean;
  readonly onFold: (id: string) => void;
}) {
  const styles = useSheet();
  const secret = item.kind === "secret";
  const name = secret ? item.name : item.site;
  return (
    <TableLine>
      <TableRow
        testID={`vault-item-${item.id}`}
        removes={{
          testID: `vault-remove-${item.id}`,
          label: secret ? words.vaultForget : words.vaultUnlink,
          name,
          asked: secret ? "forgetSecret" : "unlinkSite",
          run: () => removeItem(item),
        }}
        opens={{
          label: name,
          mark: open ? "chevron-up" : "chevron-down",
          run: () => onFold(open ? "" : item.id),
        }}
      >
        <NamedCell
          cell="tableHalf"
          name={name}
          under={secret ? item.hosts.join(", ") : item.host}
        >
          <Mark of="vault" label={name} icon={icon} />
        </NamedCell>
        <View style={styles.tableRest}>
          <Text numberOfLines={1} style={styles.tableSaid}>
            {secret ? (item.username ?? item.label) : item.account}
          </Text>
          <Text numberOfLines={1} style={styles.tableUnder}>
            {keptTogether(item.detail)}
          </Text>
        </View>
      </TableRow>
      {open ? (
        <View testID="vault-item-page" style={styles.tableFold}>
          <VaultForm
            item={item}
            note={note}
            busy={busy}
            away={away}
            onDone={() => onFold("")}
            onCancel={() => onFold("")}
          />
        </View>
      ) : null}
    </TableLine>
  );
}
