import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { Pressable, ScrollView, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import type { ConnectorList, ConnectorPreset } from "../link/link";
import { Arrived } from "../page/Arrived";
import { useHeadRoom, useListEnd } from "../page/end";
import { CHEVRON, PAGE_ICON } from "../page/look";
import { palettes, placed, spacing, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { SearchField } from "./ConnectorForm";
import { ConnectorMark } from "./ConnectorMark";
import { shownPresets } from "./filter";
import { connectorSheets, type ConnectorSheet } from "./look";
import { CONNECTOR_FORM, OWN_PRESET } from "./where";
import { connectors } from ".";

export function ConnectorAddPage() {
  const scheme = useScheme();
  const styles = connectorSheets[scheme];
  const { list } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );

  return (
    <SafeAreaView
      testID="connector-add-page"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.connectorAdd} />
      <Arrived
        value={list}
        render={(arrived, away) => (
          <PresetPicker list={arrived} away={away} scheme={scheme} />
        )}
      />
    </SafeAreaView>
  );
}

function PresetPicker({
  list,
  away,
  scheme,
}: {
  readonly list: ConnectorList;
  readonly away: boolean;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const styles = connectorSheets[scheme];
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
  const [query, setQuery] = useState("");
  const visible = shownPresets(list.presets, query);
  const direct = visible.filter((preset) => !preset.pcOnly);
  const pcOnly = visible.filter((preset) => preset.pcOnly);

  function choose(preset: string) {
    if (away) {
      return;
    }
    tick();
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
        clearTestID="connector-preset-search-clear"
        placeholder={words.searchConnectors}
        query={query}
        onChange={setQuery}
        styles={styles}
        scheme={scheme}
      />
      <DirectGroup
        presets={direct}
        away={away}
        styles={styles}
        scheme={scheme}
        onChoose={choose}
      />
      <PcOnlyGroup presets={pcOnly} away={away} styles={styles} />
    </ScrollView>
  );
}

function DirectGroup({
  presets,
  away,
  styles,
  scheme,
  onChoose,
}: {
  readonly presets: readonly ConnectorPreset[];
  readonly away: boolean;
  readonly styles: ConnectorSheet;
  readonly scheme: Scheme;
  readonly onChoose: (preset: string) => void;
}) {
  const palette = palettes[scheme];
  return (
    <View style={styles.sectionBlock}>
      <View style={styles.sectionHead}>
        <Text accessibilityRole="header" style={styles.sectionTitle}>
          {words.connectorSuggested}
        </Text>
      </View>
      <View style={away ? styles.cardAway : styles.card}>
        {presets.map((preset) => (
          <View key={preset.id}>
            <Pressable
              testID={`connector-preset-${preset.id}`}
              accessibilityRole="button"
              accessibilityLabel={preset.title}
              disabled={away}
              onPress={() => onChoose(preset.id)}
              style={({ pressed }) =>
                pressed ? styles.rowPressed : styles.row
              }
            >
              <ConnectorMark label={preset.title} icon={null} styles={styles} />
              <View style={styles.main}>
                <Text numberOfLines={1} style={styles.name}>
                  {preset.title}
                </Text>
                <Text numberOfLines={2} style={styles.sub}>
                  {keptTogether(preset.about)}
                </Text>
              </View>
              <Ionicons
                name="chevron-forward"
                size={CHEVRON}
                color={palette.muted}
              />
            </Pressable>
            <View style={styles.seam} />
          </View>
        ))}
        <Pressable
          testID="connector-add-own"
          accessibilityRole="button"
          accessibilityLabel={words.connectorOwn}
          disabled={away}
          onPress={() => onChoose(OWN_PRESET)}
          style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
        >
          <View style={styles.mark}>
            <Ionicons name="add" size={PAGE_ICON} color={palette.text} />
          </View>
          <View style={styles.main}>
            <Text numberOfLines={1} style={styles.name}>
              {words.connectorOwn}
            </Text>
            <Text numberOfLines={2} style={styles.sub}>
              {keptTogether(words.connectorOwnAbout)}
            </Text>
          </View>
          <Ionicons
            name="chevron-forward"
            size={CHEVRON}
            color={palette.muted}
          />
        </Pressable>
      </View>
    </View>
  );
}

function PcOnlyGroup({
  presets,
  away,
  styles,
}: {
  readonly presets: readonly ConnectorPreset[];
  readonly away: boolean;
  readonly styles: ConnectorSheet;
}) {
  if (presets.length === 0) {
    return null;
  }
  const lastId = presets.at(-1)?.id ?? "";
  return (
    <View testID="connector-pc-only-group" style={styles.sectionBlock}>
      <View style={styles.sectionHead}>
        <Text accessibilityRole="header" style={styles.sectionTitle}>
          {words.connectorPcOnlyGroup}
        </Text>
        <Text style={styles.sectionNote}>
          {keptTogether(words.connectorPcOnly)}
        </Text>
      </View>
      <View style={away ? styles.cardAway : styles.card}>
        {presets.map((preset) => (
          <View key={preset.id}>
            <View
              testID={`connector-preset-pc-${preset.id}`}
              style={styles.rowStatic}
            >
              <ConnectorMark label={preset.title} icon={null} styles={styles} />
              <View style={styles.main}>
                <Text numberOfLines={1} style={styles.name}>
                  {preset.title}
                </Text>
                <Text numberOfLines={2} style={styles.sub}>
                  {keptTogether(preset.about)}
                </Text>
              </View>
            </View>
            {preset.id === lastId ? null : <View style={styles.seam} />}
          </View>
        ))}
      </View>
    </View>
  );
}
