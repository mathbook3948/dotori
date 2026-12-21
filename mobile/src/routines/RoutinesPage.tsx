import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { ICON, ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { Pulled } from "../chat/Pulled";
import { Toggle } from "../chat/Toggle";
import { logoOf } from "../chat/TrafficLine";
import type { Hinted, RoutineList, RoutineRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { routines } from ".";

const REMOVING = [{ name: "delete", label: words.removeRoutine }];

export function RoutinesPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const list = useSyncExternalStore(routines.subscribe, routines.snapshot);

  return (
    <SafeAreaView
      testID="routines"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.routines} />
      <Arrived
        value={list}
        render={(arrived) => (
          <Listed list={arrived} styles={styles} scheme={scheme} />
        )}
      />
    </SafeAreaView>
  );
}

function Listed({
  list,
  styles,
  scheme,
}: {
  readonly list: RoutineList;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const empty = list.routines.length === 0 && list.broken.length === 0;
  if (empty) {
    return (
      <View style={styles.pageEmpty}>
        <Ionicons
          name="alarm-outline"
          size={ICON * 1.6}
          color={palettes[scheme].muted}
        />
        <Text testID="routines-empty" style={styles.pageEmptyTitle}>
          {keptTogether(list.empty.title)}
        </Text>
        <Text style={styles.pageEmptyHint}>
          {keptTogether(list.empty.hint)}
        </Text>
        <Failed failed={list.failed} styles={styles} />
      </View>
    );
  }
  return (
    <View style={styles.pageList}>
      <FlatList
        data={list.routines}
        keyExtractor={(row) => row.id}
        renderItem={({ item }) => (
          <Routine row={item} styles={styles} scheme={scheme} />
        )}
        ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
        style={styles.pageCard}
      />
      <Foot list={list} styles={styles} />
    </View>
  );
}

function Foot({
  list,
  styles,
}: {
  readonly list: RoutineList;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.pageFoot}>
      {list.broken.map((broken) => (
        <Broken key={broken.id} broken={broken} styles={styles} />
      ))}
      <Failed failed={list.failed} styles={styles} />
    </View>
  );
}

function Broken({
  broken,
  styles,
}: {
  readonly broken: Hinted;
  readonly styles: Sheet;
}) {
  return (
    <View testID="routine-broken" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(broken.title)}</Text>
      <Text style={styles.pageWrongHint}>{keptTogether(broken.hint)}</Text>
    </View>
  );
}

function Failed({
  failed,
  styles,
}: {
  readonly failed: string | null;
  readonly styles: Sheet;
}) {
  return failed === null ? null : (
    <View testID="routines-failed" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(failed)}</Text>
    </View>
  );
}

function Routine({
  row,
  styles,
  scheme,
}: {
  readonly row: RoutineRow;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];

  return (
    <Pulled
      testID="routine"
      shape="routine"
      styles={styles}
      icon="trash-outline"
      color={palette.danger}
      said={{
        label: row.about === "" ? row.name : `${row.name}, ${row.about}`,
        actions: REMOVING,
        onAction: () => routines.remove(row.id),
      }}
      onPulled={() => routines.remove(row.id)}
    >
      <View style={styles.routineMark}>
        <Mark app={row.app} scheme={scheme} />
      </View>
      <View style={styles.routineMain}>
        <Text style={styles.routineName}>{keptTogether(row.name)}</Text>
        {row.about === "" ? null : (
          <Text testID="routine-about" style={styles.routineAbout}>
            {keptTogether(row.about)}
          </Text>
        )}
        <Text style={styles.routineUnder}>{keptTogether(row.under)}</Text>
        {row.next === null ? null : (
          <Text testID="routine-next" style={styles.routineNext}>
            {row.next}
          </Text>
        )}
        {row.failed === null ? null : (
          <Text style={styles.routineFailed}>{keptTogether(row.failed)}</Text>
        )}
      </View>
      <Toggle
        id="routine-switch"
        label={row.name}
        on={row.on}
        onTurn={(on) => routines.turn(row.id, on)}
        styles={styles}
      />
    </Pulled>
  );
}

function Mark({
  app,
  scheme,
}: {
  readonly app: string | null;
  readonly scheme: Scheme;
}) {
  const glyph = app === null ? null : logoOf(app);
  return (
    <Ionicons
      name={glyph ?? "chatbox-ellipses-outline"}
      size={ICON_SMALL + 2}
      color={palettes[scheme].text}
    />
  );
}
