import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { View } from "react-native";
import { useSheet } from "../chat/desk";
import { tick } from "../feel";
import { presets as marks } from "../icons.gen";
import type { ConnectorList, ConnectorPreset } from "../link/link";
import { Arrived } from "../page/Arrived";
import { ICON_SMALL } from "../chat/look";
import { Icon } from "../page/Icon";
import { MarkTile } from "../page/MarkTile";
import { PaneSearch, PaneTop } from "../page/Pane";
import { NamedCell, Table, TableLine, TableRow } from "../page/Table";
import {
  SettingsBody,
  SettingsHead,
  SettingsPane,
} from "../settings/SettingsPane";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { shownPresets } from "./filter";
import { CONNECTOR_FORM, OWN_PRESET } from "./where";
import { connectors } from ".";

export function PresetsPane() {
  const router = useRouter();
  const { list } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const [query, setQuery] = useState("");
  return (
    <SettingsPane testID="connector-add-page" section="connectors">
      <SettingsHead>
        <PaneTop
          title={words.connectorAdd}
          closes={false}
          onBack={() => router.back()}
        />
        <PaneSearch
          testID="connector-preset-search"
          place="title"
          value={query}
          placeholder={words.searchConnectors}
          onChange={setQuery}
        />
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={list}
          render={(arrived, away) => (
            <Presets list={arrived} query={query} away={away} />
          )}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

export function Presets({
  list,
  query,
  away,
}: {
  readonly list: ConnectorList;
  readonly query: string;
  readonly away: boolean;
}) {
  const router = useRouter();
  const found = shownPresets(list.presets, query);

  function choose(preset: string) {
    if (away) {
      return;
    }
    tick();
    connectors.openAdd();
    router.navigate({ pathname: CONNECTOR_FORM, params: { preset } });
  }

  return (
    <Table
      columns={[
        { id: "known", name: words.connectorSuggested, cell: "tableRest" },
      ]}
      ends={1}
    >
      {found.map((preset) => (
        <TableLine key={preset.id}>
          <TableRow
            testID={`connector-preset-${preset.id}`}
            opens={{
              label: preset.title,
              mark: "chevron-forward",
              run: () => choose(preset.id),
            }}
          >
            <Preset preset={preset} />
          </TableRow>
        </TableLine>
      ))}
      <TableLine>
        <TableRow
          testID="connector-add-own"
          opens={{
            label: words.connectorOwn,
            mark: "chevron-forward",
            run: () => choose(OWN_PRESET),
          }}
        >
          <NamedCell
            cell="tableNamedWide"
            name={words.connectorOwn}
            under={words.connectorOwnAbout}
          >
            <Own />
          </NamedCell>
        </TableRow>
      </TableLine>
    </Table>
  );
}

function Preset({ preset }: { readonly preset: ConnectorPreset }) {
  return (
    <NamedCell cell="tableNamedWide" name={preset.title} under={preset.about}>
      <MarkTile xml={marks[preset.id]} />
    </NamedCell>
  );
}

function Own() {
  const styles = useSheet();
  return (
    <View style={styles.tableMark}>
      <Icon name="add" size={ICON_SMALL} color={palettes[useScheme()].text} />
    </View>
  );
}
