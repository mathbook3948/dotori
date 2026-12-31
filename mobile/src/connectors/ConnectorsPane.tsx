import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { iconOf } from "../entries/filter";
import { Mark } from "../entries/Mark";
import { WideFields, WideNote } from "../entries/WideForm";
import { tick } from "../feel";
import type {
  ConnectorItem,
  ConnectorList,
  ConnectorLogin,
  ConnectorStatus,
  SiteIcon,
} from "../link/link";
import { Arrived } from "../page/Arrived";
import { ADD_ICON } from "../page/formParts";
import { Icon } from "../page/Icon";
import { PaneAbout, PaneSearch, PaneTop } from "../page/Pane";
import { Press } from "../page/Press";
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
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { Editor } from "./ConnectorEditor";
import { RowLogin } from "./LoginBox";
import { removeItem } from "./remove";
import { Presets } from "./PresetsPane";
import { CONNECTOR_ADD } from "./where";
import { connectors } from ".";

type Icons = ReadonlyMap<string, SiteIcon>;

export function ConnectorsPane({
  initialOpen,
}: {
  readonly initialOpen: string;
}) {
  const { list, icons, saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(initialOpen);
  const picks = list !== null && list.items.length === 0;

  function fold(id: string) {
    if (id === "") {
      connectors.cancelPending();
    } else {
      connectors.open(id);
    }
    setOpen(id);
  }

  return (
    <SettingsPane testID="connectors" section="connectors">
      <SettingsHead>
        <PaneTop title={words.partConnectors} closes={false}>
          {picks || list === null ? null : <Add />}
        </PaneTop>
        <PaneAbout said={words.connectorsAbout} />
        {picks ? (
          <PaneSearch
            testID="connector-preset-search"
            value={query}
            placeholder={words.searchConnectors}
            onChange={setQuery}
          />
        ) : null}
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={list}
          render={(arrived, away) =>
            picks ? (
              <Presets list={arrived} query={query} away={away} />
            ) : (
              <Listed
                list={arrived}
                icons={icons}
                open={open}
                saving={saving}
                away={away}
                onFold={fold}
              />
            )
          }
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Add() {
  const styles = useSheet();
  const router = useRouter();
  return (
    <Press
      testID="connector-add"
      onPress={() => {
        tick();
        connectors.openAdd();
        router.navigate(CONNECTOR_ADD);
      }}
      styles={styles}
      look="deskAdd"
    >
      <Icon
        name="add"
        size={ADD_ICON}
        wideSize={ADD_ICON}
        color={palettes[useScheme()].muted}
      />
      <Text style={styles.deskAddText}>{words.connectorAdd}</Text>
    </Press>
  );
}

function Listed({
  list,
  icons,
  open,
  saving,
  away,
  onFold,
}: {
  readonly list: ConnectorList;
  readonly icons: Icons;
  readonly open: string;
  readonly saving: string | null;
  readonly away: boolean;
  readonly onFold: (id: string) => void;
}) {
  const columns: readonly Column[] = [
    { id: "connector", name: words.connectorColumn, cell: "tableForty" },
    { id: "where", name: words.connectorWhere, cell: "tableRest" },
  ];
  return (
    <View>
      <Table columns={columns} ends={2}>
        {list.items.map((item) => (
          <Item
            key={item.id}
            item={item}
            list={list}
            icon={item.kind === "mcp" ? iconOf(icons, item.icon) : null}
            open={open === item.id}
            busy={saving === item.id}
            away={away}
            onFold={onFold}
          />
        ))}
      </Table>
      {list.note?.item === null ? (
        <WideNote testID="connectors-note" text={list.note.text} />
      ) : null}
    </View>
  );
}

function rowLogin(list: ConnectorList, item: string): ConnectorLogin | null {
  const { login } = list;
  return login !== null && !login.fromForm && login.item === item
    ? login
    : null;
}

function whereOf(item: ConnectorItem): string {
  if (item.kind === "mcp") {
    return item.location;
  }
  return item.kind === "script" ? item.hosts : item.status;
}

function Item({
  item,
  list,
  icon,
  open,
  busy,
  away,
  onFold,
}: {
  readonly item: ConnectorItem;
  readonly list: ConnectorList;
  readonly icon: SiteIcon | null;
  readonly open: boolean;
  readonly busy: boolean;
  readonly away: boolean;
  readonly onFold: (id: string) => void;
}) {
  const styles = useSheet();
  const broken = item.kind === "broken";
  return (
    <TableLine>
      <TableRow
        testID={`connector-item-${item.id}`}
        removes={{
          testID: `connector-remove-${item.id}`,
          label: words.connectorRemove,
          name: item.name,
          asked: "removeConnector",
          run: () => removeItem(item),
        }}
        opens={
          broken
            ? null
            : {
                label: item.name,
                mark: open ? "chevron-up" : "chevron-down",
                run: () => onFold(open ? "" : item.id),
              }
        }
      >
        <NamedCell
          cell="tableForty"
          name={item.name}
          under={item.kind === "script" ? item.description : ""}
        >
          <Mark of="connector" label={item.name} icon={icon} />
        </NamedCell>
        <Text
          numberOfLines={1}
          style={[
            styles.tableRest,
            broken ? styles.formAlarm : styles.tableSaidFaint,
          ]}
        >
          {whereOf(item)}
        </Text>
      </TableRow>
      <Below item={item} login={rowLogin(list, item.id)} away={away} />
      {open ? (
        <View testID="connector-item-page" style={styles.tableFold}>
          <WideFields>
            <Editor
              list={list}
              item={item}
              note={list.note?.item === item.id ? list.note : null}
              busy={busy}
              away={away}
              onDone={() => onFold("")}
              onCancel={() => onFold("")}
            />
          </WideFields>
        </View>
      ) : null}
    </TableLine>
  );
}

function Below({
  item,
  login,
  away,
}: {
  readonly item: ConnectorItem;
  readonly login: ConnectorLogin | null;
  readonly away: boolean;
}) {
  const styles = useSheet();
  if (item.kind === "broken" || (item.status === null && login === null)) {
    return null;
  }
  if (item.kind === "script") {
    return (
      <View style={styles.tableBelow}>
        <Status id={item.id} status={item.status} />
      </View>
    );
  }
  return (
    <View style={styles.tableBelow}>
      <RowLogin item={item} login={login} away={away} />
    </View>
  );
}

function Status({
  id,
  status,
}: {
  readonly id: string;
  readonly status: ConnectorStatus | null;
}) {
  return status === null ? null : (
    <WideNote
      testID={`connector-status-${id}`}
      text={status.text}
      warns={status.tone === "warn"}
    />
  );
}
