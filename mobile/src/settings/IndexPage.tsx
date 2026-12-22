import { useLocalSearchParams, useRouter, type Href } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { pageSheets, type PageSheet } from "../page/look";
import { Page } from "../page/Page";
import { Group, PreviewRow } from "../page/Rows";
import { useScheme } from "../theme";
import { USAGE } from "../usage/where";
import { filled, words } from "../words";
import { RowChoice } from "./ChoiceSheet";
import { SettingRow } from "./PartPage";
import { ABOUT, CHAT_BY, CHAT_MODEL, PC_ROW, settingFor } from "./where";
import { settings } from ".";

type Item =
  | {
      readonly kind: "row";
      readonly id: string;
      readonly part: SettingsPart;
      readonly row: SettingsRow;
      readonly under: string | null;
    }
  | {
      readonly kind: "opens";
      readonly id: string;
      readonly label: string;
      readonly value: string;
      readonly to: Href;
    };

type Shelf = {
  readonly id: string;
  readonly name: string;
  readonly items: readonly Item[];
};

type Pages = {
  readonly index: SettingsPage | null;
  readonly general: SettingsPage;
  readonly instructions: SettingsPage | null;
  readonly model: SettingsPage | null;
  readonly connectors: SettingsPage | null;
  readonly vault: SettingsPage | null;
};

function useShown(part: SettingsPart): SettingsPage | null {
  const shown = settings.of(part);
  return useSyncExternalStore(shown.subscribe, shown.snapshot);
}

export function IndexPage() {
  const index = useShown("index");
  const general = useShown("general");
  const instructions = useShown("instructions");
  const model = useShown("model");
  const connectors = useShown("connectors");
  const vault = useShown("vault");
  const { choosing: asked } = useLocalSearchParams<{ choosing?: string }>();
  const [choosing, setChoosing] = useState<string | null>(asked ?? null);
  return (
    <Page testID="settings" title={words.settings}>
      <Arrived
        value={general}
        render={(arrived, away) => (
          <Shelves
            pages={{
              index,
              general: arrived,
              instructions,
              model,
              connectors,
              vault,
            }}
            away={away}
            choosing={choosing}
            choose={setChoosing}
          />
        )}
      />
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

function chosenOf(row: SettingsRow | undefined): string {
  if (row?.value.kind === "text") {
    return row.value.text;
  }
  if (row?.value.kind !== "choice") {
    return "";
  }
  const { chosen, options, blank } = row.value;
  return options.find((option) => option.id === chosen)?.label ?? blank;
}

function modelOf(page: SettingsPage | null): string {
  const named = (id: string) => page?.rows.find((row) => row.id === id);
  return chosenOf(named(CHAT_MODEL) ?? named(CHAT_BY));
}

function lists(page: SettingsPage | null, part: SettingsPart): boolean {
  return (page?.rows ?? []).some(
    (row) => row.value.kind === "opens" && row.value.part === part,
  );
}

function rowsOf(
  page: SettingsPage | null,
  part: SettingsPart,
  kind: SettingsRow["value"]["kind"],
  under: string | null,
): readonly Item[] {
  return (page?.rows ?? [])
    .filter((row) => row.value.kind === kind && row.id !== PC_ROW)
    .map((row) => ({ kind: "row", id: `${part}:${row.id}`, part, row, under }));
}

function opens(id: string, label: string, value: string, to: Href): Item {
  return { kind: "opens", id, label, value, to };
}

function shelvesOf(pages: Pages): readonly Shelf[] {
  const instructionsRow = pages.instructions?.rows.at(0);
  const kept =
    pages.vault === null
      ? ""
      : filled(words.keptCount, { count: String(pages.vault.rows.length) });
  const shelves: readonly Shelf[] = [
    {
      id: "assistant",
      name: words.shelfAssistant,
      items: [
        ...rowsOf(pages.general, "general", "text", null),
        opens(
          "instructions",
          instructionsRow?.label ?? words.partInstructions,
          firstLine(pages.instructions),
          settingFor("instructions"),
        ),
        ...rowsOf(pages.general, "general", "choice", null),
      ],
    },
    {
      id: "ai",
      name: words.shelfAi,
      items: [
        opens(
          "model",
          words.partModel,
          modelOf(pages.model),
          settingFor("model"),
        ),
        ...(lists(pages.index, "sub_sessions")
          ? [
              opens(
                "sub_sessions",
                words.partSubSessions,
                "",
                settingFor("sub_sessions"),
              ),
            ]
          : []),
        opens("usage", words.usage, "", USAGE),
      ],
    },
    {
      id: "ask",
      name: words.shelfAsk,
      items: [
        ...rowsOf(pages.general, "general", "toggle", null),
        ...rowsOf(pages.connectors, "connectors", "choice", words.shelfAsk),
      ],
    },
    {
      id: "messengers",
      name: words.shelfMessengers,
      items: rowsOf(pages.connectors, "connectors", "shown", null),
    },
    {
      id: "pc",
      name: words.shelfPc,
      items: [
        opens("vault", words.partVault, kept, settingFor("vault")),
        opens("about", words.partAbout, "", ABOUT),
      ],
    },
  ];
  return shelves.filter((shelf) => shelf.items.length > 0);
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
  choosing,
  choose,
}: {
  readonly pages: Pages;
  readonly away: boolean;
  readonly choosing: string | null;
  readonly choose: (id: string | null) => void;
}) {
  const styles = pageSheets[useScheme()];
  const shelves = shelvesOf(pages);
  const chosen = shelves
    .flatMap((shelf) => shelf.items)
    .find((item) => item.id === choosing);
  const opened = chosen?.kind === "row" ? chosen : null;
  return (
    <>
      <FlatList
        data={shelves}
        keyExtractor={(shelf) => shelf.id}
        renderItem={({ item }) => (
          <View testID={`shelf-${item.id}`}>
            <Text accessibilityRole="header" style={styles.shelfName}>
              {item.name}
            </Text>
            <Group away={away}>
              {item.items.map((shown) => (
                <Shown
                  key={shown.id}
                  item={shown}
                  away={away}
                  choose={choose}
                />
              ))}
            </Group>
          </View>
        )}
        ListHeaderComponent={<Notes notes={notesOf(pages)} styles={styles} />}
        ItemSeparatorComponent={() => <View style={styles.gap} />}
        keyboardShouldPersistTaps="handled"
        keyboardDismissMode="interactive"
        contentContainerStyle={styles.list}
      />
      {opened === null ? null : (
        <RowChoice
          part={opened.part}
          row={opened.row}
          under={opened.under}
          onClose={() => choose(null)}
        />
      )}
    </>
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
  readonly choose: (id: string) => void;
}) {
  const scheme = useScheme();
  const router = useRouter();
  if (item.kind === "opens") {
    return (
      <PreviewRow
        testID={`settings-${item.id}`}
        label={item.label}
        under={null}
        value={item.value}
        onOpen={() => router.navigate(item.to)}
      />
    );
  }
  return (
    <SettingRow
      row={item.row}
      part={item.part}
      away={away}
      choose={() => choose(item.id)}
      scheme={scheme}
    />
  );
}
