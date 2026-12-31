import { useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { Character } from "../character/Character";
import { moves } from "../character/look";
import { useSheet } from "../chat/desk";
import type { SettingsPage, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { palettes, size, useScheme } from "../theme";
import { SettingsBody, SettingsPane } from "./SettingsPane";
import { WideRow } from "./WideRow";
import { UPDATE, VERSION } from "./where";
import { settings } from ".";

const face = moves(size.about);

export function AboutPane() {
  const shown = settings.of("about");
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <SettingsPane testID="about" section="about">
      <SettingsBody>
        <Arrived value={page} render={(arrived) => <Told page={arrived} />} />
      </SettingsBody>
    </SettingsPane>
  );
}

function textOf(row: SettingsRow | undefined): string {
  return row?.value.kind === "shown" ? row.value.text : "";
}

function Told({ page }: { readonly page: SettingsPage }) {
  const styles = useSheet();
  const scheme = useScheme();
  const version = page.rows.find((row) => row.id === VERSION);
  const cards = [
    { id: UPDATE, rows: page.rows.filter((row) => row.id === UPDATE) },
    {
      id: "facts",
      rows: page.rows.filter((row) => row.id !== UPDATE && row.id !== VERSION),
    },
  ].filter((card) => card.rows.length > 0);
  return (
    <>
      <View style={styles.deskFace}>
        <Character
          side={size.about}
          ground={palettes[scheme].surface}
          scheme={scheme}
          moving={face}
        />
        <Text accessibilityRole="header" style={styles.deskName}>
          {version?.label ?? ""}
        </Text>
        <Text testID="about-version" selectable style={styles.deskVersion}>
          {textOf(version)}
        </Text>
      </View>
      {cards.map((card) => (
        <View key={card.id} style={styles.formCard}>
          {card.rows.map((row) => (
            <View key={row.id}>
              {row === card.rows[0] ? null : <View style={styles.formSeam} />}
              <WideRow row={row} wrong={null} away narrow onChange={() => {}} />
            </View>
          ))}
        </View>
      ))}
    </>
  );
}
