import { useLocalSearchParams } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { Arrived, Said } from "../page/Arrived";
import { pageSheets, type PageSheet } from "../page/look";
import { Page } from "../page/Page";
import { Group, Named, ShownRow } from "../page/Rows";
import { connection } from "../pc";
import { palettes, useScheme, type Scheme } from "../theme";
import { tick } from "../feel";
import { words } from "../words";
import { settings } from ".";

const PARTS: readonly SettingsPart[] = [
  "general",
  "instructions",
  "model",
  "connectors",
  "vault",
  "about",
];

const TITLES = {
  index: "settings",
  general: "partGeneral",
  instructions: "partInstructions",
  model: "partModel",
  connectors: "partConnectors",
  vault: "partVault",
  about: "partAbout",
} as const satisfies Readonly<Record<SettingsPart, keyof typeof words>>;

function partNamed(named: string | undefined): SettingsPart {
  return PARTS.find((part) => part === named) ?? "general";
}

export function PartPage() {
  const { part: named } = useLocalSearchParams<{ part?: string }>();
  const part = partNamed(named);
  const shown = settings.of(part);
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <Page testID="setting-page" title={words[TITLES[part]]}>
      <Arrived
        value={page}
        render={(arrived, away) => <Rows page={arrived} away={away} />}
      />
    </Page>
  );
}

type Block =
  | { readonly id: string; readonly kind: "note"; readonly note: string }
  | {
      readonly id: string;
      readonly kind: "rows";
      readonly rows: readonly SettingsRow[];
    }
  | { readonly id: string; readonly kind: "lines"; readonly row: SettingsRow }
  | { readonly id: string; readonly kind: "pc" };

function blocksOf(page: SettingsPage): readonly Block[] {
  const note: readonly Block[] =
    page.note === null ? [] : [{ id: "note", kind: "note", note: page.note }];
  const lines = page.rows.filter(
    (row) => row.value.kind === "text" && row.value.lines,
  );
  const short = page.rows.filter((row) => !lines.includes(row));
  const rows: readonly Block[] =
    short.length === 0 ? [] : [{ id: "rows", kind: "rows", rows: short }];
  const pc: readonly Block[] =
    page.part === "about" ? [{ id: "pc", kind: "pc" }] : [];
  return [
    ...note,
    ...rows,
    ...lines.map((row) => ({ id: row.id, kind: "lines" as const, row })),
    ...pc,
  ];
}

function Rows({
  page,
  away,
}: {
  readonly page: SettingsPage;
  readonly away: boolean;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const blocks = blocksOf(page);
  if (page.rows.length === 0 && page.note === null) {
    return (
      <Said
        testID="setting-empty"
        icon="file-tray-outline"
        words={page.empty === "" ? words.nothingYet : page.empty}
      />
    );
  }
  return (
    <FlatList
      data={blocks}
      keyExtractor={(block) => block.id}
      renderItem={({ item }) => (
        <Shown
          block={item}
          part={page.part}
          away={away}
          styles={styles}
          scheme={scheme}
        />
      )}
      ItemSeparatorComponent={() => <View style={styles.gap} />}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="interactive"
      contentContainerStyle={styles.list}
    />
  );
}

function Shown({
  block,
  part,
  away,
  styles,
  scheme,
}: {
  readonly block: Block;
  readonly part: SettingsPart;
  readonly away: boolean;
  readonly styles: PageSheet;
  readonly scheme: Scheme;
}) {
  if (block.kind === "note") {
    return (
      <View testID="setting-note" style={styles.note}>
        <Text style={styles.noteText}>{block.note}</Text>
      </View>
    );
  }
  if (block.kind === "pc") {
    return <PcGroup />;
  }
  if (block.kind === "lines") {
    return (
      <Group away={away}>
        <Lines row={block.row} part={part} away={away} scheme={scheme} />
      </Group>
    );
  }
  return (
    <Group away={away}>
      {block.rows.map((row) => (
        <Row key={row.id} row={row} part={part} away={away} scheme={scheme} />
      ))}
    </Group>
  );
}

function PcGroup() {
  const { pc } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  return pc === null ? null : (
    <Group testID="settings-pc">
      <ShownRow label={words.thisPc} under={null} value={pc.name} />
      <ShownRow label={words.pcAddress} under={null} value={pc.address} />
    </Group>
  );
}

function Lines({
  row,
  part,
  away,
  scheme,
}: {
  readonly row: SettingsRow;
  readonly part: SettingsPart;
  readonly away: boolean;
  readonly scheme: Scheme;
}) {
  const styles = pageSheets[scheme];
  const [typed, setTyped] = useState<string | null>(null);
  const { value } = row;
  if (value.kind !== "text") {
    return null;
  }

  function kept() {
    if (typed !== null) {
      settings.set(part, row.id, typed);
      setTyped(null);
    }
  }

  return (
    <TextInput
      testID={`setting-${row.id}`}
      accessibilityLabel={row.label}
      value={typed ?? value.text}
      onChangeText={setTyped}
      onBlur={kept}
      editable={!away}
      multiline
      maxLength={value.longest}
      placeholder={value.blank === "" ? row.label : value.blank}
      placeholderTextColor={palettes[scheme].muted}
      style={styles.lines}
    />
  );
}

function Row({
  row,
  part,
  away,
  scheme,
}: {
  readonly row: SettingsRow;
  readonly part: SettingsPart;
  readonly away: boolean;
  readonly scheme: Scheme;
}) {
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];
  const [typed, setTyped] = useState<string | null>(null);
  const { value } = row;

  function kept() {
    if (typed !== null) {
      settings.set(part, row.id, typed);
      setTyped(null);
    }
  }

  if (value.kind === "choice") {
    return (
      <View style={styles.stacked}>
        <Named label={row.label} under={row.under} wide />
        <View accessibilityRole="radiogroup" style={styles.segments}>
          {value.options.map((option) => (
            <Pressable
              key={option.id}
              testID={`setting-${row.id}-${option.id}`}
              role="radio"
              aria-checked={option.id === value.chosen}
              disabled={away}
              onPress={() => {
                tick();
                settings.set(part, row.id, option.id);
              }}
              style={
                option.id === value.chosen ? styles.segmentOn : styles.segment
              }
            >
              <Text
                numberOfLines={1}
                style={
                  option.id === value.chosen
                    ? styles.segmentTextOn
                    : styles.segmentText
                }
              >
                {option.label}
              </Text>
            </Pressable>
          ))}
        </View>
      </View>
    );
  }
  if (value.kind === "text" || value.kind === "secret") {
    const secret = value.kind === "secret";
    const shown = value.kind === "text" ? value.text : "";
    const blank =
      value.kind === "text"
        ? value.blank
        : value.set
          ? words.secretKept
          : words.secretNone;
    return (
      <View style={styles.row}>
        <Named label={row.label} under={row.under} />
        <TextInput
          testID={`setting-${row.id}`}
          accessibilityLabel={row.label}
          value={typed ?? shown}
          onChangeText={setTyped}
          onBlur={kept}
          onSubmitEditing={kept}
          editable={!away}
          maxLength={value.kind === "text" ? value.longest : undefined}
          secureTextEntry={secret}
          placeholder={blank}
          placeholderTextColor={palette.muted}
          autoCapitalize="none"
          autoCorrect={!secret}
          returnKeyType="done"
          style={styles.input}
        />
      </View>
    );
  }
  if (value.kind === "opens") {
    return <ShownRow label={row.label} under={row.under} value="" />;
  }
  return (
    <ShownRow
      testID={`setting-${row.id}`}
      label={row.label}
      under={row.under}
      value={value.text}
    />
  );
}
