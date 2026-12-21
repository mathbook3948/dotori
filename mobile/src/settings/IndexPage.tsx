import { useRouter, type Href } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { pageSheets, type PageSheet } from "../page/look";
import { Page } from "../page/Page";
import { Group, PreviewRow, ShownRow } from "../page/Rows";
import { useScheme } from "../theme";
import { lastMonth, usage } from "../usage";
import { USAGE } from "../usage/where";
import { filled, words } from "../words";
import { ChoiceSheet, type Choosing } from "./ChoiceSheet";
import { SettingRow } from "./PartPage";
import { PC_ROW, settingFor } from "./where";
import { settings } from ".";

type Item =
  | {
      readonly kind: "typed";
      readonly id: string;
      readonly part: SettingsPart;
      readonly row: SettingsRow;
    }
  | {
      readonly kind: "choice";
      readonly id: string;
      readonly part: SettingsPart;
      readonly row: SettingsRow;
      readonly under: string | null;
    }
  | {
      readonly kind: "opens";
      readonly id: string;
      readonly label: string;
      readonly under: string | null;
      readonly value: string;
      readonly to: Href;
      readonly month: boolean;
    }
  | { readonly kind: "shown"; readonly id: string; readonly row: SettingsRow };

type Shelf = {
  readonly id: string;
  readonly name: string | null;
  readonly items: readonly Item[];
};

type Pages = {
  readonly general: SettingsPage;
  readonly instructions: SettingsPage | null;
  readonly model: SettingsPage | null;
  readonly connectors: SettingsPage | null;
  readonly vault: SettingsPage | null;
  readonly about: SettingsPage | null;
  readonly total: string;
};

function useShown(part: SettingsPart): SettingsPage | null {
  const shown = settings.of(part);
  return useSyncExternalStore(shown.subscribe, shown.snapshot);
}

export function IndexPage() {
  const general = useShown("general");
  const instructions = useShown("instructions");
  const model = useShown("model");
  const connectors = useShown("connectors");
  const vault = useShown("vault");
  const about = useShown("about");
  const { report } = useSyncExternalStore(
    lastMonth.subscribe,
    lastMonth.snapshot,
  );
  const [choosing, setChoosing] = useState<Choosing | null>(null);
  return (
    <Page testID="settings" title={words.settings}>
      <Arrived
        value={general}
        render={(arrived, away) => (
          <Shelves
            pages={{
              general: arrived,
              instructions,
              model,
              connectors,
              vault,
              about,
              total: report?.total ?? "",
            }}
            away={away}
            choose={setChoosing}
          />
        )}
      />
      {choosing === null ? null : (
        <ChoiceSheet choosing={choosing} onClose={() => setChoosing(null)} />
      )}
    </Page>
  );
}

function firstLine(page: SettingsPage | null): string {
  const text = page?.rows.find((row) => row.value.kind === "text")?.value;
  if (text?.kind !== "text") {
    return "";
  }
  const typed = text.text.trim() === "" ? text.blank : text.text;
  return typed.trim().split("\n")[0] ?? "";
}

function rowsOf(
  page: SettingsPage | null,
  part: SettingsPart,
  kind: SettingsRow["value"]["kind"],
  under: string | null,
): readonly Item[] {
  return (page?.rows ?? [])
    .filter((row) => row.value.kind === kind && row.id !== PC_ROW)
    .map((row): Item =>
      kind === "choice"
        ? { kind, id: `${part}:${row.id}`, part, row, under }
        : kind === "shown"
          ? { kind, id: `${part}:${row.id}`, row }
          : { kind: "typed", id: `${part}:${row.id}`, part, row },
    );
}

function shelvesOf(pages: Pages): readonly Shelf[] {
  const instructionsRow = pages.instructions?.rows.at(0);
  const assistant: readonly Item[] = [
    ...rowsOf(pages.general, "general", "text", null),
    {
      kind: "opens",
      id: "instructions",
      label: instructionsRow?.label ?? words.partInstructions,
      under: null,
      value: firstLine(pages.instructions),
      to: settingFor("instructions"),
      month: false,
    },
    {
      kind: "opens",
      id: "model",
      label: words.partModel,
      under: null,
      value: firstLine(pages.model),
      to: settingFor("model"),
      month: false,
    },
    ...rowsOf(pages.general, "general", "choice", null),
  ];
  const asks = rowsOf(pages.connectors, "connectors", "choice", words.shelfAsk);
  const messengers = rowsOf(pages.connectors, "connectors", "shown", null);
  const kept: readonly Item[] = [
    {
      kind: "opens",
      id: "vault",
      label: words.partVault,
      under: null,
      value:
        pages.vault === null
          ? ""
          : filled(words.keptCount, {
              count: String(pages.vault.rows.length),
            }),
      to: settingFor("vault"),
      month: false,
    },
    {
      kind: "opens",
      id: "usage",
      label: words.usage,
      under: words.lastMonth,
      value: pages.total,
      to: USAGE,
      month: true,
    },
  ];
  const pc = pages.general.rows
    .filter((row) => row.id === PC_ROW)
    .map((row): Item => ({
      kind: "typed",
      id: `general:${row.id}`,
      part: "general",
      row: { ...row, label: words.pcName },
    }));
  const shelves: readonly Shelf[] = [
    { id: "assistant", name: words.shelfAssistant, items: assistant },
    { id: "ask", name: words.shelfAsk, items: asks },
    { id: "messengers", name: words.shelfMessengers, items: messengers },
    { id: "kept", name: null, items: kept },
    { id: "pc", name: words.shelfPc, items: pc },
  ];
  return shelves.filter((shelf) => shelf.items.length > 0);
}

function versionOf(about: SettingsPage | null): string {
  const row = about?.rows.at(0);
  return row?.value.kind === "shown" ? `${row.label} ${row.value.text}` : "";
}

type Note = { readonly id: string; readonly note: string };

function notesOf(pages: Pages): readonly Note[] {
  return [pages.general, pages.connectors].flatMap((page) =>
    page === null || page.note === null
      ? []
      : [{ id: page.part, note: page.note }],
  );
}

function Shelves({
  pages,
  away,
  choose,
}: {
  readonly pages: Pages;
  readonly away: boolean;
  readonly choose: (choosing: Choosing) => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const version = versionOf(pages.about);
  return (
    <FlatList
      data={shelvesOf(pages)}
      keyExtractor={(shelf) => shelf.id}
      renderItem={({ item }) => (
        <View testID={`shelf-${item.id}`}>
          {item.name === null ? null : (
            <Text accessibilityRole="header" style={styles.shelfName}>
              {item.name}
            </Text>
          )}
          <Group away={away}>
            {item.items.map((shown) => (
              <Shown key={shown.id} item={shown} away={away} choose={choose} />
            ))}
          </Group>
        </View>
      )}
      ListHeaderComponent={<Notes notes={notesOf(pages)} styles={styles} />}
      ListFooterComponent={
        <Text testID="settings-version" style={styles.footer}>
          {version}
        </Text>
      }
      ItemSeparatorComponent={() => <View style={styles.gap} />}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="interactive"
      contentContainerStyle={styles.list}
    />
  );
}

function Notes({
  notes,
  styles,
}: {
  readonly notes: readonly Note[];
  readonly styles: PageSheet;
}) {
  return (
    <View>
      {notes.map((item) => (
        <View key={item.id} testID="setting-note" style={styles.note}>
          <Text style={styles.noteText}>{item.note}</Text>
        </View>
      ))}
    </View>
  );
}

function Shown({
  item,
  away,
  choose,
}: {
  readonly item: Item;
  readonly away: boolean;
  readonly choose: (choosing: Choosing) => void;
}) {
  const scheme = useScheme();
  const router = useRouter();
  if (item.kind === "typed") {
    return (
      <SettingRow row={item.row} part={item.part} away={away} scheme={scheme} />
    );
  }
  if (item.kind === "shown") {
    return (
      <ShownRow
        testID={`setting-${item.row.id}`}
        label={item.row.label}
        under={item.row.under}
        value={item.row.value.kind === "shown" ? item.row.value.text : ""}
      />
    );
  }
  if (item.kind === "opens") {
    return (
      <PreviewRow
        testID={`settings-${item.id}`}
        label={item.label}
        under={item.under}
        value={item.value}
        onOpen={() => {
          if (item.month) {
            usage.choose("month");
          }
          router.navigate(item.to);
        }}
      />
    );
  }
  const { row, part, under } = item;
  const { value } = row;
  if (value.kind !== "choice") {
    return null;
  }
  const chosen = value.options.find((option) => option.id === value.chosen);
  return (
    <PreviewRow
      testID={`setting-${row.id}`}
      label={row.label}
      under={row.under}
      value={chosen?.label ?? ""}
      onOpen={() => {
        if (away) {
          return;
        }
        choose({
          title: row.label,
          under,
          chosen: value.chosen,
          options: value.options,
          choose: (option) => settings.set(part, row.id, option),
        });
      }}
    />
  );
}
