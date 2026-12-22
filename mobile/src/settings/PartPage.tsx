import { useLocalSearchParams } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Text, TextInput, View } from "react-native";
import { sheets } from "../chat/look";
import { Toggle } from "../chat/Toggle";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyCard } from "../page/Empty";
import { pageSheets, type PageSheet } from "../page/look";
import { Page } from "../page/Page";
import {
  ActionRow,
  Group,
  LinkRow,
  Named,
  PreviewRow,
  ShownRow,
} from "../page/Rows";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { RowChoice } from "./ChoiceSheet";
import { OFF, ON } from "./store";
import { settings } from ".";

const PARTS: readonly SettingsPart[] = [
  "general",
  "instructions",
  "model",
  "sub_sessions",
  "connectors",
  "vault",
];

const TITLES = {
  index: "settings",
  general: "partGeneral",
  instructions: "partInstructions",
  model: "partModel",
  sub_sessions: "partSubSessions",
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
      readonly name: string;
      readonly rows: readonly SettingsRow[];
    }
  | { readonly id: string; readonly kind: "lines"; readonly row: SettingsRow };

function withRow(blocks: readonly Block[], row: SettingsRow): readonly Block[] {
  if (row.value.kind === "text" && row.value.lines) {
    return [...blocks, { id: row.id, kind: "lines", row }];
  }
  const last = blocks.at(-1);
  if (last?.kind === "rows" && last.name === row.group) {
    return [...blocks.slice(0, -1), { ...last, rows: [...last.rows, row] }];
  }
  return [
    ...blocks,
    { id: row.id, kind: "rows", name: row.group, rows: [row] },
  ];
}

function blocksOf(page: SettingsPage): readonly Block[] {
  const note: readonly Block[] =
    page.note === null ? [] : [{ id: "note", kind: "note", note: page.note }];
  return page.rows.reduce(withRow, note);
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
  const { choosing: asked } = useLocalSearchParams<{ choosing?: string }>();
  const [choosing, setChoosing] = useState<string | null>(asked ?? null);
  const blocks = blocksOf(page);
  const chosen = page.rows.find((row) => row.id === choosing);
  if (page.rows.length === 0 && page.note === null) {
    return (
      <EmptyCard
        testID="setting-empty"
        said={page.empty === "" ? words.nothingYet : page.empty}
      />
    );
  }
  return (
    <>
      <FlatList
        testID="setting-rows"
        data={blocks}
        keyExtractor={(block) => block.id}
        renderItem={({ item }) => (
          <Shown
            block={item}
            part={page.part}
            away={away}
            choose={setChoosing}
            styles={styles}
            scheme={scheme}
          />
        )}
        ItemSeparatorComponent={() => <View style={styles.gap} />}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="interactive"
        contentContainerStyle={styles.list}
      />
      {chosen === undefined ? null : (
        <RowChoice
          part={page.part}
          row={chosen}
          under={null}
          onClose={() => setChoosing(null)}
        />
      )}
    </>
  );
}

function Shown({
  block,
  part,
  away,
  choose,
  styles,
  scheme,
}: {
  readonly block: Block;
  readonly part: SettingsPart;
  readonly away: boolean;
  readonly choose: (row: string) => void;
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
  if (block.kind === "lines") {
    return (
      <Group away={away}>
        <Lines row={block.row} part={part} away={away} scheme={scheme} />
      </Group>
    );
  }
  return (
    <View>
      {block.name === "" ? null : (
        <Text accessibilityRole="header" style={styles.shelfName}>
          {block.name}
        </Text>
      )}
      <Group away={away}>
        {block.rows.map((row) => (
          <SettingRow
            key={row.id}
            row={row}
            part={part}
            away={away}
            choose={() => choose(row.id)}
            scheme={scheme}
          />
        ))}
      </Group>
    </View>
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

export function SettingRow({
  row,
  part,
  away,
  choose,
  scheme,
}: {
  readonly row: SettingsRow;
  readonly part: SettingsPart;
  readonly away: boolean;
  readonly choose?: () => void;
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
    const chosen = value.options.find((option) => option.id === value.chosen);
    return (
      <PreviewRow
        testID={`setting-${row.id}`}
        label={row.label}
        under={row.under}
        value={chosen?.label ?? value.blank}
        onOpen={() => {
          if (!away) {
            choose?.();
          }
        }}
      />
    );
  }
  if (value.kind === "toggle") {
    return (
      <View style={styles.row}>
        <Named label={row.label} under={row.under} wide />
        <Toggle
          id={`setting-${row.id}`}
          label={row.label}
          on={value.on}
          onTurn={(on) => {
            if (!away) {
              settings.set(part, row.id, on ? ON : OFF);
            }
          }}
          styles={sheets[scheme]}
        />
      </View>
    );
  }
  if (value.kind === "action") {
    return (
      <ActionRow
        testID={`setting-${row.id}`}
        label={row.label}
        removes={value.removes}
        onAct={() => {
          if (!away) {
            settings.set(part, row.id, "");
          }
        }}
      />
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
          autoCorrect={false}
          keyboardType={
            value.kind === "text" && value.digits ? "number-pad" : "default"
          }
          returnKeyType="done"
          style={styles.input}
        />
      </View>
    );
  }
  if (value.kind === "link") {
    return (
      <LinkRow
        testID={`setting-${row.id}`}
        label={row.label}
        under={row.under}
        value={value.text}
        url={value.url}
      />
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
