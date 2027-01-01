import { Ionicons } from "@expo/vector-icons";
import { useLocalSearchParams } from "expo-router";
import { useRef, useState, useSyncExternalStore } from "react";
import { FlatList, Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { Arrived } from "../page/Arrived";
import { Confirm } from "../page/Confirm";
import { EmptyPart } from "../page/Empty";
import { Page } from "../page/Page";
import { Failed, WrongFoot } from "../page/Wrong";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { Pulled } from "../chat/Pulled";
import { Toggle } from "../chat/Toggle";
import { logoOf } from "../chat/origin";
import type { RoutineList, RoutineRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { routines } from ".";
import { RoutinesPane } from "./RoutinesPane";
import { useWide } from "../room";

const FIRST_ROWS = 10;
const SOUGHT_AT = 0.3;

export function RoutinesPage() {
  return useWide() ? <RoutinesPane /> : <SmallRoutinesPage />;
}

function SmallRoutinesPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const list = useSyncExternalStore(routines.subscribe, routines.snapshot);
  const { id = null } = useLocalSearchParams<{ id?: string }>();
  const [asking, setAsking] = useState<RoutineRow | null>(null);

  return (
    <Page testID="routines" title={words.routines} aboveEdge>
      <Arrived
        value={list}
        render={(arrived) => (
          <Listed
            list={arrived}
            sought={id}
            styles={styles}
            scheme={scheme}
            onRemove={setAsking}
          />
        )}
      />
      {asking === null ? null : (
        <Confirm
          testID="routine-remove"
          ask={{
            name: asking.name,
            title: words.asks.removeRoutine.title,
            yes: words.asks.removeRoutine.yes,
          }}
          onYes={() => routines.remove(asking.id)}
          onClose={() => setAsking(null)}
        />
      )}
    </Page>
  );
}

function Listed({
  list,
  sought,
  styles,
  scheme,
  onRemove,
}: {
  readonly list: RoutineList;
  readonly sought: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onRemove: (row: RoutineRow) => void;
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
        <Failed testID="routines-failed" failed={list.failed} />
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
            onRemove={() => onRemove(item)}
          />
        )}
        ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
        style={styles.pageCard}
      />
      <WrongFoot
        broken={list.broken}
        brokenID="routine-broken"
        failed={list.failed}
        failedID="routines-failed"
      />
    </View>
  );
}

function Routine({
  row,
  sought,
  styles,
  scheme,
  onRemove,
}: {
  readonly row: RoutineRow;
  readonly sought: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onRemove: () => void;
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
        onAction: onRemove,
      }}
      onPulled={onRemove}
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
