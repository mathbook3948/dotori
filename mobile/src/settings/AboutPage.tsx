import { useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import { Character } from "../character/Character";
import { moves } from "../character/look";
import type { SettingsPage, SettingsPart, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { useListEnd, useHeadRoom } from "../page/end";
import { ABOUT_FACE, pageSheets } from "../page/look";
import { Page } from "../page/Page";
import { Group } from "../page/Rows";
import { useWide } from "../room";
import { palettes, placed, spacing, useScheme } from "../theme";
import { words } from "../words";
import { SettingRow } from "./PartPage";
import { PC_ROW, UPDATE, VERSION } from "./where";
import { AboutPane } from "./AboutPane";
import { settings } from ".";

const face = moves(ABOUT_FACE);

export function AboutPage() {
  return useWide() ? <AboutPane /> : <Narrow />;
}

function Narrow() {
  const about = settings.of("about");
  const general = settings.of("general");
  const said = useSyncExternalStore(about.subscribe, about.snapshot);
  const pc = useSyncExternalStore(general.subscribe, general.snapshot);
  return (
    <Page testID="about" title={words.partAbout}>
      <Arrived
        value={said}
        render={(arrived, away) => (
          <Cards about={arrived} general={pc} away={away} />
        )}
      />
    </Page>
  );
}

type Card = {
  readonly id: string;
  readonly rows: readonly Told[];
};

type Told = { readonly part: SettingsPart; readonly row: SettingsRow };

function cardsOf(
  about: SettingsPage,
  general: SettingsPage | null,
): readonly Card[] {
  const name = (general?.rows ?? [])
    .filter((row) => row.id === PC_ROW)
    .map((row): Told => ({
      part: "general",
      row: { ...row, label: words.pcName },
    }));
  const told = about.rows
    .filter((row) => row.id !== VERSION)
    .map((row): Told => ({ part: "about", row }));
  const cards: readonly Card[] = [
    { id: UPDATE, rows: told.filter(({ row }) => row.id === UPDATE) },
    {
      id: "pc",
      rows: [...name, ...told.filter(({ row }) => row.id !== UPDATE)],
    },
  ];
  return cards.filter((card) => card.rows.length > 0);
}

function Cards({
  about,
  general,
  away,
}: {
  readonly about: SettingsPage;
  readonly general: SettingsPage | null;
  readonly away: boolean;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const end = useListEnd();
  const { room, lift } = useHeadRoom();
  return (
    <FlatList
      data={cardsOf(about, general)}
      keyExtractor={(card) => card.id}
      renderItem={({ item }) => (
        <Group away={away}>
          {item.rows.map(({ part, row }) => (
            <SettingRow
              key={row.id}
              row={row}
              part={part}
              away={away}
              scheme={scheme}
            />
          ))}
        </Group>
      )}
      ListHeaderComponent={
        <Head
          version={about.rows.find((row) => row.id === VERSION)}
          note={general?.note ?? null}
        />
      }
      ItemSeparatorComponent={() => <View style={styles.gap} />}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="interactive"
      style={placed({ marginTop: lift })}
      contentContainerStyle={[
        styles.list,
        placed({ paddingTop: room + spacing.sm, paddingBottom: end }),
      ]}
    />
  );
}

function Head({
  version,
  note,
}: {
  readonly version: SettingsRow | undefined;
  readonly note: string | null;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const said = version?.value.kind === "shown" ? version.value.text : "";
  return (
    <View style={styles.aboutHead}>
      <Character
        side={ABOUT_FACE}
        ground={palettes[scheme].canvas}
        scheme={scheme}
        moving={face}
      />
      <Text accessibilityRole="header" style={styles.aboutName}>
        {version?.label ?? ""}
      </Text>
      <Text testID="about-version" selectable style={styles.aboutVersion}>
        {said}
      </Text>
      {note === null ? null : (
        <View testID="setting-note" style={styles.note}>
          <Text style={styles.noteText}>{note}</Text>
        </View>
      )}
    </View>
  );
}
