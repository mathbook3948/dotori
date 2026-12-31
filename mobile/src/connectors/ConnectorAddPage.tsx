import { useRouter } from "expo-router";
import { useState, useSyncExternalStore, type ReactNode } from "react";
import { ScrollView, Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { EntryRow, SearchField } from "../entries/List";
import { entrySheets } from "../entries/look";
import { Mark } from "../entries/Mark";
import type { ConnectorList, ConnectorPreset } from "../link/link";
import { Arrived } from "../page/Arrived";
import { useHeadRoom, useListEnd } from "../page/end";
import { Page } from "../page/Page";
import { placed, spacing, useScheme } from "../theme";
import { words } from "../words";
import { shownPresets } from "./filter";
import { CONNECTOR_FORM, OWN_PRESET } from "./where";
import { PresetsPane } from "./PresetsPane";
import { connectors } from ".";
import { useWide } from "../room";

export function ConnectorAddPage() {
  return useWide() ? <PresetsPane /> : <Narrow />;
}

function Narrow() {
  const { list } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );

  return (
    <Page testID="connector-add-page" title={words.connectorAdd} aboveEdge>
      <Arrived
        value={list}
        render={(arrived, away) => <PresetPicker list={arrived} away={away} />}
      />
    </Page>
  );
}

function PresetPicker({
  list,
  away,
}: {
  readonly list: ConnectorList;
  readonly away: boolean;
}) {
  const router = useRouter();
  const styles = entrySheets[useScheme()];
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
  const [query, setQuery] = useState("");
  const visible = shownPresets(list.presets, query);

  function choose(preset: string) {
    connectors.openAdd();
    router.navigate({ pathname: CONNECTOR_FORM, params: { preset } });
  }

  return (
    <ScrollView
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      style={placed({ marginTop: lift })}
      contentContainerStyle={[
        styles.body,
        placed({ paddingTop: room + spacing.sm, paddingBottom: end }),
      ]}
    >
      <SearchField
        testID="connector-preset-search"
        placeholder={words.searchConnectors}
        query={query}
        onChange={setQuery}
      />
      <DirectGroup
        presets={visible.filter((preset) => !preset.pcOnly)}
        away={away}
        onChoose={choose}
      />
      <PcOnlyGroup
        presets={visible.filter((preset) => preset.pcOnly)}
        away={away}
      />
    </ScrollView>
  );
}

function PresetGroup({
  testID,
  title,
  note,
  away,
  children,
}: {
  readonly testID?: string;
  readonly title: string;
  readonly note?: string;
  readonly away: boolean;
  readonly children: ReactNode;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <View testID={testID} style={styles.sectionBlock}>
      <View style={styles.sectionHead}>
        <Text accessibilityRole="header" style={styles.sectionTitle}>
          {title}
        </Text>
        {note === undefined ? null : (
          <Text style={styles.sectionNote}>{keptTogether(note)}</Text>
        )}
      </View>
      <View style={away ? styles.cardAway : styles.card}>{children}</View>
    </View>
  );
}

function About({ text }: { readonly text: string }) {
  const styles = entrySheets[useScheme()];
  return (
    <Text numberOfLines={2} style={styles.sub}>
      {keptTogether(text)}
    </Text>
  );
}

function DirectGroup({
  presets,
  away,
  onChoose,
}: {
  readonly presets: readonly ConnectorPreset[];
  readonly away: boolean;
  readonly onChoose: (preset: string) => void;
}) {
  const styles = entrySheets[useScheme()];
  return (
    <PresetGroup title={words.connectorSuggested} away={away}>
      {presets.map((preset) => (
        <View key={preset.id}>
          <EntryRow
            testID={`connector-preset-${preset.id}`}
            name={preset.title}
            of="connector"
            icon={null}
            disabled={away}
            onOpen={() => onChoose(preset.id)}
          >
            <About text={preset.about} />
          </EntryRow>
          <View style={styles.seam} />
        </View>
      ))}
      <EntryRow
        testID="connector-add-own"
        name={words.connectorOwn}
        of="connector"
        icon="add"
        disabled={away}
        onOpen={() => onChoose(OWN_PRESET)}
      >
        <About text={words.connectorOwnAbout} />
      </EntryRow>
    </PresetGroup>
  );
}

function PcOnlyGroup({
  presets,
  away,
}: {
  readonly presets: readonly ConnectorPreset[];
  readonly away: boolean;
}) {
  const styles = entrySheets[useScheme()];
  if (presets.length === 0) {
    return null;
  }
  const lastId = presets.at(-1)?.id ?? "";
  return (
    <PresetGroup
      testID="connector-pc-only-group"
      title={words.connectorPcOnlyGroup}
      note={words.connectorPcOnly}
      away={away}
    >
      {presets.map((preset) => (
        <View key={preset.id}>
          <View
            testID={`connector-preset-pc-${preset.id}`}
            style={styles.rowStatic}
          >
            <Mark of="connector" label={preset.title} icon={null} />
            <View style={styles.main}>
              <Text numberOfLines={1} style={styles.name}>
                {preset.title}
              </Text>
              <About text={preset.about} />
            </View>
          </View>
          {preset.id === lastId ? null : <View style={styles.seam} />}
        </View>
      ))}
    </PresetGroup>
  );
}
