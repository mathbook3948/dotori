import { Ionicons } from "@expo/vector-icons";
import { useLocalSearchParams } from "expo-router";
import { useRef, useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { Pulled } from "../chat/Pulled";
import { Toggle } from "../chat/Toggle";
import { logoOf } from "../chat/OriginHead";
import type { Hinted, RoutineList, RoutineRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { routines } from ".";

const FIRST_ROWS = 10;
const SOUGHT_AT = 0.3;

export function RoutinesPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const list = useSyncExternalStore(routines.subscribe, routines.snapshot);
  const { id = null } = useLocalSearchParams<{ id?: string }>();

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
          <Listed list={arrived} sought={id} styles={styles} scheme={scheme} />
        )}
      />
    </SafeAreaView>
  );
}

function Listed({
  list,
  sought,
  styles,
  scheme,
}: {
  readonly list: RoutineList;
  readonly sought: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const rows = useRef<FlatList<RoutineRow>>(null);
  const brought = useRef(false);
  const at = list.routines.findIndex((row) => row.id === sought);

  function bring() {
    if (at < 0 || brought.current) {
      return;
    }
    brought.current = true;
    rows.current?.scrollToIndex({
      index: at,
      viewPosition: SOUGHT_AT,
      animated: false,
    });
  }

  const empty = list.routines.length === 0 && list.broken.length === 0;
  if (empty) {
    return (
      <EmptyPart
        testID="routines-empty"
        icon="alarm-outline"
        title={list.empty.title}
        hint={list.empty.hint}
      >
        <Failed failed={list.failed} styles={styles} />
      </EmptyPart>
    );
  }
  return (
    <View style={styles.listPage}>
      <FlatList
        ref={rows}
        data={list.routines}
        keyExtractor={(row) => row.id}
        initialNumToRender={Math.max(FIRST_ROWS, at + 1)}
        onContentSizeChange={bring}
        onScrollToIndexFailed={(failed) => {
          brought.current = false;
          rows.current?.scrollToOffset({
            offset: failed.averageItemLength * failed.index,
            animated: false,
          });
        }}
        renderItem={({ item }) => (
          <Routine
            row={item}
            sought={item.id === sought}
            styles={styles}
            scheme={scheme}
          />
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
  sought,
  styles,
  scheme,
}: {
  readonly row: RoutineRow;
  readonly sought: boolean;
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
        actions: [{ name: "delete", label: words.removeRoutine }],
        onAction: () => routines.remove(row.id),
      }}
      onPulled={() => routines.remove(row.id)}
    >
      {sought ? (
        <View
          testID="routine-sought"
          pointerEvents="none"
          style={styles.routineSought}
        />
      ) : null}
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
