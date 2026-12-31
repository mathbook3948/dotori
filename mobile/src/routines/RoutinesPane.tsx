import { useLocalSearchParams, useRouter } from "expo-router";
import { useRef, useSyncExternalStore, type ComponentRef } from "react";
import { ScrollView, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL } from "../chat/look";
import { logoOf } from "../chat/origin";
import { Toggle } from "../chat/Toggle";
import type { RoutineList, RoutineRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { Icon } from "../page/Icon";
import { Pane, PaneAbout, PaneHead, PaneMain, PaneTop } from "../page/Pane";
import {
  NamedCell,
  Table,
  TableLine,
  TableRow,
  type Column,
} from "../page/Table";
import { Failed, WrongFoot } from "../page/Wrong";
import { settingFor } from "../settings/where";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { routines } from ".";

const SOUGHT_ROOM = 120;

export function RoutinesPane() {
  const styles = useSheet();
  const list = useSyncExternalStore(routines.subscribe, routines.snapshot);
  const { id = null } = useLocalSearchParams<{ id?: string }>();
  const scroller = useRef<ComponentRef<typeof ScrollView>>(null);
  const brought = useRef(false);

  function bring(y: number) {
    if (!brought.current) {
      brought.current = true;
      scroller.current?.scrollTo({
        y: Math.max(0, y - SOUGHT_ROOM),
        animated: false,
      });
    }
  }

  return (
    <Pane testID="routines">
      <PaneMain>
        <PaneHead>
          <PaneTop title={words.routines} />
          <PaneAbout said={list?.about ?? ""}>
            <Zone />
          </PaneAbout>
        </PaneHead>
        <ScrollView
          ref={scroller}
          style={styles.paneBody}
          contentContainerStyle={styles.paneInside}
        >
          <Arrived
            value={list}
            render={(arrived) => (
              <Listed list={arrived} sought={id} onSought={bring} />
            )}
          />
        </ScrollView>
      </PaneMain>
    </Pane>
  );
}

function Zone() {
  const styles = useSheet();
  const router = useRouter();
  return (
    <Text style={styles.paneAbout}>
      {words.zoneBefore}{" "}
      <Text
        testID="zone-general"
        accessibilityRole="link"
        onPress={() => router.navigate(settingFor("general"))}
        style={styles.paneLink}
      >
        {words.zoneLink}
      </Text>
      {words.zoneAfter}
    </Text>
  );
}

function Listed({
  list,
  sought,
  onSought,
}: {
  readonly list: RoutineList;
  readonly sought: string | null;
  readonly onSought: (y: number) => void;
}) {
  if (list.routines.length === 0 && list.broken.length === 0) {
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
  const columns: readonly Column[] = [
    { id: "routine", name: words.routineColumn, cell: "tableNamed" },
    { id: "next", name: words.nextColumn, cell: "tableRest" },
    { id: "on", name: words.onColumn, cell: "tableSwitch" },
  ];
  return (
    <View>
      {list.routines.length === 0 ? null : (
        <Table columns={columns} ends={1}>
          {list.routines.map((row) => (
            <Routine
              key={row.id}
              row={row}
              sought={row.id === sought}
              onSought={onSought}
            />
          ))}
        </Table>
      )}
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
  onSought,
}: {
  readonly row: RoutineRow;
  readonly sought: boolean;
  readonly onSought: (y: number) => void;
}) {
  const styles = useSheet();
  const { text } = palettes[useScheme()];
  const logo = row.app === null ? null : logoOf(row.app);
  return (
    <TableLine
      sought={sought}
      onLayout={(event) => {
        if (sought) {
          onSought(event.nativeEvent.layout.y);
        }
      }}
    >
      <TableRow
        testID={`routine-${row.id}`}
        removes={{
          testID: `routine-remove-${row.id}`,
          label: words.removeRoutine,
          name: row.name,
          asked: "removeRoutine",
          run: () => routines.remove(row.id),
        }}
      >
        <NamedCell cell="tableNamed" name={row.name} under={row.about}>
          <View style={styles.routineMark}>
            <Icon
              name={logo ?? "chatbox-ellipses-outline"}
              size={ICON_SMALL}
              color={text}
            />
          </View>
        </NamedCell>
        <View style={styles.tableRest}>
          <Text
            testID="routine-next"
            numberOfLines={1}
            style={styles.tableSaid}
          >
            {row.next ?? row.under}
          </Text>
          {row.next === null ? null : (
            <Text numberOfLines={1} style={styles.tableUnder}>
              {row.under}
            </Text>
          )}
        </View>
        <View style={styles.tableSwitch}>
          <Toggle
            id={`routine-switch-${row.id}`}
            label={row.name}
            on={row.on}
            onTurn={(on) => routines.turn(row.id, on)}
            styles={styles}
          />
        </View>
      </TableRow>
      {row.failed === null ? null : (
        <Text style={styles.tableWrong}>{keptTogether(row.failed)}</Text>
      )}
    </TableLine>
  );
}
