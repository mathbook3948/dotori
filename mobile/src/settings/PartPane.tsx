import { useState, useSyncExternalStore } from "react";
import { View } from "react-native";
import { useSheet } from "../chat/desk";
import type { SettingsPage, SettingsRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { FormGroup, FormNotes } from "../page/Form";
import { PaneTop } from "../page/Pane";
import { words } from "../words";
import { SettingsBody, SettingsHead, SettingsPane } from "./SettingsPane";
import { WideRow } from "./WideRow";
import { settings } from ".";

export type PanePart = "profile" | "desk" | "desk_model";

const TITLES = {
  profile: "partProfile",
  desk: "partGeneral",
  desk_model: "partModel",
} as const satisfies Readonly<Record<PanePart, keyof typeof words>>;

export function PartPane({ part }: { readonly part: PanePart }) {
  const shown = settings.of(part);
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <SettingsPane
      testID="setting-page"
      section={part === "desk_model" ? "model" : part}
    >
      <SettingsHead>
        <PaneTop title={words[TITLES[part]]} closes={false} />
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={page}
          render={(arrived, away) => <Groups page={arrived} away={away} />}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

type Group = {
  readonly id: string;
  readonly name: string;
  readonly about: string;
  readonly rows: readonly SettingsRow[];
};

function groupsOf(rows: readonly SettingsRow[]): readonly Group[] {
  return rows.reduce<readonly Group[]>((groups, row) => {
    const last = groups.at(-1);
    if (last?.name === row.group) {
      return [...groups.slice(0, -1), { ...last, rows: [...last.rows, row] }];
    }
    // react-doctor-disable-next-line react-doctor/no-spread-accumulator-in-reduce
    return [
      ...groups,
      {
        id: row.id,
        name: row.group,
        about: row.groupAbout ?? "",
        rows: [row],
      },
    ];
  }, []);
}

function Groups({
  page,
  away,
}: {
  readonly page: SettingsPage;
  readonly away: boolean;
}) {
  const styles = useSheet();
  const lined = page.part !== "desk_model";
  const [changed, setChanged] = useState<string | null>(null);
  const known = page.rows.some((row) => row.id === changed);
  return (
    <>
      {known ? null : <FormNotes under={null} wrong={page.note} />}
      {groupsOf(page.rows).map((group) => (
        <FormGroup key={group.id} title={group.name} about={group.about}>
          <View style={styles.formCard}>
            <View style={lined ? null : styles.formRows}>
              {group.rows.map((row) => (
                <View key={row.id}>
                  {lined && row !== group.rows[0] ? (
                    <View style={styles.formSeam} />
                  ) : null}
                  <WideRow
                    row={row}
                    wrong={row.id === changed ? page.note : null}
                    away={away}
                    narrow={page.part === "desk"}
                    onChange={(value) => {
                      setChanged(row.id);
                      settings.set(page.part, row.id, value);
                    }}
                  />
                </View>
              ))}
            </View>
          </View>
        </FormGroup>
      ))}
    </>
  );
}
