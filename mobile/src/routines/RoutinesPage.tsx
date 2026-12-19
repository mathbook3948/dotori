import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useRef, useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, View } from "react-native";
import { GestureDetector, usePanGesture } from "react-native-gesture-handler";
import Animated, {
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import {
  ICON,
  ICON_SMALL,
  PULL_TO_REPLY,
  sheets,
  type Sheet,
} from "../chat/look";
import { Toggle } from "../chat/Toggle";
import { logoOf } from "../chat/TrafficLine";
import { tick } from "../feel";
import type { Hinted, RoutineList, RoutineRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { routines } from ".";

const SETTLE_MS = 180;
const REMOVING = [{ name: "delete", label: words.removeRoutine }];
const START_PULL = 12;
const STAY_STILL = 10;

export function RoutinesPage() {
  const router = useRouter();
  const scheme = useScheme();
  const styles = sheets[scheme];
  const list = useSyncExternalStore(routines.subscribe, routines.snapshot);

  function back() {
    tick();
    router.back();
  }

  return (
    <SafeAreaView
      testID="routines"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <View style={styles.pageHead}>
        <Pressable
          testID="back"
          accessibilityRole="button"
          accessibilityLabel={words.back}
          onPress={back}
          style={styles.pageBack}
        >
          <Ionicons
            name="chevron-back"
            size={ICON}
            color={palettes[scheme].text}
          />
        </Pressable>
        <Text accessibilityRole="header" style={styles.pageTitle}>
          {words.routines}
        </Text>
      </View>
      <Listed list={list} styles={styles} scheme={scheme} />
    </SafeAreaView>
  );
}

function Listed({
  list,
  styles,
  scheme,
}: {
  readonly list: RoutineList | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (list === null) {
    return null;
  }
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
  const passed = useRef(false);
  const pull = useSharedValue(0);
  const palette = palettes[scheme];

  const pan = usePanGesture({
    runOnJS: true,
    activeOffsetX: [-START_PULL, START_PULL],
    failOffsetY: [-STAY_STILL, STAY_STILL],
    onUpdate(event) {
      const moved = Math.max(
        -PULL_TO_REPLY * 1.6,
        Math.min(0, event.translationX),
      );
      pull.set(moved);
      const past = moved <= -PULL_TO_REPLY;
      if (past !== passed.current) {
        passed.current = past;
        if (past) {
          tick();
        }
      }
    },
    onDeactivate() {
      if (passed.current) {
        routines.remove(row.id);
      }
      passed.current = false;
      pull.set(withTiming(0, { duration: SETTLE_MS }));
    },
  });

  const sliding = useAnimatedStyle(() => ({
    transform: [{ translateX: pull.get() }],
  }));
  const showing = useAnimatedStyle(() => ({
    opacity: Math.min(1, -pull.get() / PULL_TO_REPLY),
  }));

  return (
    <View testID="routine" style={styles.routineSlot}>
      <Animated.View style={[styles.routineGone, showing]}>
        <Ionicons name="trash-outline" size={ICON} color={palette.danger} />
      </Animated.View>
      <GestureDetector gesture={pan}>
        <Animated.View
          accessible
          accessibilityLabel={row.name}
          accessibilityActions={REMOVING}
          onAccessibilityAction={() => routines.remove(row.id)}
          style={[styles.routineRow, sliding]}
        >
          <View style={styles.routineMark}>
            <Mark app={row.app} scheme={scheme} />
          </View>
          <View style={styles.routineMain}>
            <Text style={styles.routineName}>{keptTogether(row.name)}</Text>
            <Text style={styles.routineUnder}>{keptTogether(row.under)}</Text>
            {row.next === null ? null : (
              <Text testID="routine-next" style={styles.routineNext}>
                {row.next}
              </Text>
            )}
            {row.failed === null ? null : (
              <Text style={styles.routineFailed}>
                {keptTogether(row.failed)}
              </Text>
            )}
          </View>
          <Toggle
            id="routine-switch"
            label={row.name}
            on={row.on}
            onTurn={(on) => routines.turn(row.id, on)}
            styles={styles}
          />
        </Animated.View>
      </GestureDetector>
    </View>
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
