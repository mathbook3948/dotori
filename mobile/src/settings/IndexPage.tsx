import { useLocalSearchParams, useRouter, type Href } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { connectors as connectorsStore } from "../connectors";
import { CONNECTORS } from "../connectors/where";
import { Arrived } from "../page/Arrived";
import { useListEnd, useHeadRoom } from "../page/end";
import { pageSheets, type PageSheet } from "../page/look";
import { Page } from "../page/Page";
import { Group, PreviewRow } from "../page/Rows";
import { useWide } from "../room";
import { placed, spacing, useScheme } from "../theme";
import { USAGE } from "../usage/where";
import { vault as vaultStore } from "../vault";
import { VAULT } from "../vault/where";
import { filled, words } from "../words";
import { PartPane } from "./PartPane";
import { RowChoice } from "./RowChoice";
import { SettingRow } from "./PartPage";
import { ABOUT, CHAT_BY, CHAT_MODEL, PC_ROW, settingFor } from "./where";
import { settings } from ".";

type Item =
  | {
      readonly kind: "row";
      readonly id: string;
      readonly part: SettingsPart;
      readonly row: SettingsRow;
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
  readonly general: SettingsPage;
  readonly instructions: SettingsPage | null;
  readonly model: SettingsPage | null;
  readonly connectors: SettingsPage | null;
  readonly connectorsCount: number | null;
  readonly vaultCount: number | null;
};

function useShown(part: SettingsPart): SettingsPage | null {
  const shown = settings.of(part);
  return useSyncExternalStore(shown.subscribe, shown.snapshot);
}

export function IndexPage() {
  return useWide() ? <PartPane part="profile" /> : <Narrow />;
}

function Narrow() {
  const general = useShown("general");
  const instructions = useShown("instructions");
  const model = useShown("model");
  const connectors = useShown("connectors");
  const { list: keptConnectors } = useSyncExternalStore(
    connectorsStore.subscribe,
    connectorsStore.snapshot,
  );
  const { list: keptVault } = useSyncExternalStore(
    vaultStore.subscribe,
    vaultStore.snapshot,
  );
  const { choosing: asked } = useLocalSearchParams<{ choosing?: string }>();
  const [choosing, setChoosing] = useState<string | null>(asked ?? null);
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
              connectorsCount:
                keptConnectors === null ? null : keptConnectors.items.length,
              vaultCount: keptVault === null ? null : keptVault.items.length,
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
  if (row?.value.kind === "text" || row?.value.kind === "shown") {
    return row.value.text;
  }
  if (row?.value.kind !== "choice") {
    return "";
  }
  const { chosen, options, blank, longest } = row.value;
  const typed = longest === null || chosen === "" ? blank : chosen;
  return options.find((option) => option.id === chosen)?.label ?? typed;
}

function modelOf(page: SettingsPage | null): string {
  const named = (id: string) => page?.rows.find((row) => row.id === id);
  return chosenOf(named(CHAT_MODEL) ?? named(CHAT_BY));
}

function rowsOf(
  page: SettingsPage | null,
  part: SettingsPart,
  kind: SettingsRow["value"]["kind"],
): readonly Item[] {
  return (page?.rows ?? [])
    .filter((row) => row.value.kind === kind && row.id !== PC_ROW)
    .map((row) => ({ kind: "row", id: `${part}:${row.id}`, part, row }));
}

function opens(id: string, label: string, value: string, to: Href): Item {
  return { kind: "opens", id, label, value, to };
}

function countLabel(count: number | null): string {
  return count === null
    ? ""
    : filled(words.keptCount, { count: String(count) });
}

function shelvesOf(pages: Pages): readonly Shelf[] {
  const instructionsRow = pages.instructions?.rows.at(0);
  const kept = countLabel(pages.vaultCount);
  const keptConnectors = countLabel(pages.connectorsCount);
  const shelves: readonly Shelf[] = [
    {
      id: "assistant",
      name: words.shelfAssistant,
      items: [
        ...rowsOf(pages.general, "general", "text"),
        opens(
          "instructions",
          instructionsRow?.label ?? words.partInstructions,
          firstLine(pages.instructions),
          settingFor("instructions"),
        ),
        ...rowsOf(pages.general, "general", "choice"),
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
        opens("usage", words.usage, "", USAGE),
      ],
    },
    {
      id: "messengers",
      name: words.shelfMessengers,
      items: rowsOf(pages.connectors, "connectors", "shown"),
    },
    {
      id: "pc",
      name: words.shelfPc,
      items: [
        opens("connectors", words.partConnectors, keptConnectors, CONNECTORS),
        opens("vault", words.partVault, kept, VAULT),
        opens("about", words.partAbout, "", ABOUT),
      ],
    },
  ];
  return shelves.filter((shelf) => shelf.items.length > 0);
}

type Note = { readonly id: string; readonly note: string };

function notesOf({ general }: Pages): readonly Note[] {
  return general.note === null
    ? []
    : [{ id: general.part, note: general.note }];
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
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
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
        style={placed({ marginTop: lift })}
        contentContainerStyle={[
          styles.list,
          placed({ paddingTop: room + spacing.sm, paddingBottom: end }),
        ]}
      />
      {opened === null ? null : (
        <RowChoice
          part={opened.part}
          row={opened.row}
          under={null}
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
