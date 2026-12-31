import { useState, useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { Toggle } from "../chat/Toggle";
import type { SettingsPage, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { FormNotes } from "../page/Form";
import { PaneAbout, PaneTop } from "../page/Pane";
import { words } from "../words";
import { SettingsBody, SettingsHead, SettingsPane } from "./SettingsPane";
import { WideRow } from "./WideRow";
import { messengersOf, type Messenger } from "./messengers";
import { OFF, ON } from "./store";
import { settings } from ".";

const PART = "messengers";

export function MessengersPane() {
  const shown = settings.of(PART);
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <SettingsPane testID="setting-page" section={PART}>
      <SettingsHead>
        <PaneTop title={words.partMessengers} closes={false} />
        <PaneAbout said={page?.about ?? ""} />
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={page}
          render={(arrived, away) => <Messengers page={arrived} away={away} />}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Messengers({
  page,
  away,
}: {
  readonly page: SettingsPage;
  readonly away: boolean;
}) {
  const styles = useSheet();
  const [changed, setChanged] = useState<string | null>(null);
  const messengers = messengersOf(page.rows);
  const known = messengers.some(({ id }) => id === changed);
  return (
    <>
      {known ? null : <FormNotes under={null} wrong={page.note} />}
      <View style={styles.formCard}>
        {messengers.map((messenger) => (
          <View key={messenger.id}>
            {messenger === messengers[0] ? null : (
              <View style={styles.formSeam} />
            )}
            <Linked
              messenger={messenger}
              wrong={messenger.id === changed ? page.note : null}
              away={away}
              onChange={(row, value) => {
                setChanged(messenger.id);
                settings.set(PART, row.id, value);
              }}
            />
          </View>
        ))}
      </View>
    </>
  );
}

function Linked({
  messenger,
  wrong,
  away,
  onChange,
}: {
  readonly messenger: Messenger;
  readonly wrong: string | null;
  readonly away: boolean;
  readonly onChange: (row: SettingsRow, value: string) => void;
}) {
  const styles = useSheet();
  return (
    <View style={styles.formRows}>
      <Head
        messenger={messenger}
        away={away}
        onTurn={(on) => {
          onChange(messenger.row, on ? ON : OFF);
        }}
      />
      {messenger.needs.map((row) => (
        <WideRow
          key={row.id}
          row={row}
          wrong={null}
          away={away}
          narrow={false}
          onChange={(value) => {
            onChange(row, value);
          }}
        />
      ))}
      {wrong === null ? null : <FormNotes under={null} wrong={wrong} />}
    </View>
  );
}

function Head({
  messenger,
  away,
  onTurn,
}: {
  readonly messenger: Messenger;
  readonly away: boolean;
  readonly onTurn: (on: boolean) => void;
}) {
  const styles = useSheet();
  const { row, on } = messenger;
  const status = row.status ?? null;
  return (
    <View style={styles.formHead}>
      <View style={styles.formHeadSaid}>
        <Text accessibilityRole="header" style={styles.formHeadName}>
          {row.label}
        </Text>
        <FormNotes under={row.under} wrong={null} />
        {status === null ? null : (
          <Text
            testID={`setting-${row.id}-status`}
            style={status.tone === "warn" ? styles.tableWarn : styles.formAlarm}
          >
            {keptTogether(status.text)}
          </Text>
        )}
      </View>
      <Toggle
        id={`setting-${row.id}`}
        label={row.label}
        on={on}
        onTurn={(next) => {
          if (!away) {
            onTurn(next);
          }
        }}
        styles={styles}
      />
    </View>
  );
}
