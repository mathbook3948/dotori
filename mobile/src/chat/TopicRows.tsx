import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
} from "react";
import { View } from "react-native";
import { GestureDetector } from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { usePanGesture } from "../fingers";
import { arranging } from "../arranging";
import { draggedBy, movedTo } from "../arranging/order";
import { shiftOf } from "../arranging/store";
import { lift, tick } from "../feel";
import type { TopicInfo } from "../link/link";
import { motion, type Scheme } from "../theme";
import type { Sheet } from "./look";
import { HOLD_MS } from "./pull";
import type { Point } from "./store";
import { TopicItem } from "./TopicItem";
import { chat } from ".";

const LAND_MS = Number.parseInt(motion.follow.duration, 10);
const MAKE_ROOM = { duration: LAND_MS, easing: Easing.out(Easing.cubic) };

type Rows = {
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly connected: boolean;
  readonly opened: string | null | undefined;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSelect: (target: string | null) => void;
  readonly onMore: (target: TopicInfo, touch: Point) => void;
};

function unlessArranging<Given extends readonly unknown[]>(
  act: (...given: Given) => void,
) {
  return (...given: Given) => {
    if (arranging.snapshot() === null) {
      act(...given);
    }
  };
}

type Dragged = ReturnType<typeof useSharedValue<number>>;

function useRowDrag(
  id: string,
  topics: readonly TopicInfo[],
  height: number,
  dragged: Dragged,
  enabled: boolean,
) {
  const from = topics.findIndex((topic) => topic.id === id);

  function draggedNow() {
    const now = arranging.snapshot();
    return now?.id === id && !now.landing ? now : null;
  }

  return usePanGesture({
    runOnJS: true,
    touchAction: "pan-y",
    enabled,
    activateAfterLongPress: HOLD_MS,
    onActivate() {
      if (arranging.lift(topics, id)) {
        dragged.set(0);
        lift();
      }
    },
    onUpdate(event) {
      if (draggedNow() === null) {
        return;
      }
      const moved = draggedBy(event.translationY, from, topics.length, height);
      dragged.set(moved);
      if (arranging.move(Math.round(moved / height))) {
        tick();
      }
    },
    onDeactivate(event) {
      const now = draggedNow();
      if (now === null) {
        return;
      }
      const places = event.canceled ? 0 : now.places;
      dragged.set(withTiming(places * height, MAKE_ROOM));
      arranging.land(LAND_MS, !event.canceled);
    },
  });
}

function TopicRow({
  item,
  topic,
  topics,
  connected,
  opened,
  movable,
  height,
  shift,
  lifted,
  dragged,
  styles,
  scheme,
  onHeight,
  onSelect,
  onMore,
}: Rows & {
  readonly item: TopicInfo;
  readonly movable: boolean;
  readonly height: number;
  readonly shift: number;
  readonly lifted: boolean;
  readonly dragged: Dragged;
  readonly onHeight: (height: number) => void;
}) {
  const ids = topics.map((other) => other.id);
  const pan = useRowDrag(item.id, topics, height, dragged, movable);
  const acts = movable ? ids : [];

  const moving = useAnimatedStyle(() => ({
    transform: [
      { translateY: lifted ? dragged.get() : withTiming(shift, MAKE_ROOM) },
    ],
  }));

  return (
    <GestureDetector gesture={pan}>
      <Animated.View
        style={[styles.topicPlace, lifted ? styles.topicOver : null, moving]}
        onLayout={(event) => onHeight(event.nativeEvent.layout.height)}
      >
        <TopicItem
          testID={`topic-row-${item.id}`}
          moreTestID={`topic-more-${item.id}`}
          title={item.name}
          active={topic === item.id}
          unread={item.unread}
          opened={opened === item.id}
          connected={connected}
          styles={styles}
          scheme={scheme}
          onSelect={unlessArranging(() => onSelect(item.id))}
          onMore={unlessArranging((touch: Point) => {
            tick();
            onMore(item, touch);
          })}
          lifted={lifted}
          up={acts.indexOf(item.id) > 0}
          down={acts.length > 0 ? acts.at(-1) !== item.id : false}
          onMove={(places) => chat.arrangeTopics(movedTo(ids, item.id, places))}
        />
      </Animated.View>
    </GestureDetector>
  );
}

export function TopicRows({
  topic,
  topics,
  connected,
  opened,
  arranges,
  styles,
  scheme,
  onSelect,
  onMore,
}: Rows & { readonly arranges: boolean }) {
  const now = useSyncExternalStore(arranging.subscribe, arranging.snapshot);
  const rows = useRef<ComponentRef<typeof View>>(null);
  const dragged = useSharedValue(0);
  const [height, setHeight] = useState(0);
  const shown = now?.items ?? topics;
  const order = { id: shown.map((item) => item.id).join() };
  const movable = connected && arranges && shown.length > 1 && height > 0;

  return (
    <View
      key={order.id}
      ref={rows}
      testID="topic-rows"
      onLayout={() => arranging.stills(rows.current)}
    >
      {shown.map((item) => (
        <TopicRow
          key={item.id}
          item={item}
          topic={topic}
          topics={shown}
          connected={connected}
          opened={opened}
          movable={movable}
          height={height}
          shift={now === null ? 0 : shiftOf(now, item.id) * height}
          lifted={now?.id === item.id}
          dragged={dragged}
          styles={styles}
          scheme={scheme}
          onHeight={setHeight}
          onSelect={onSelect}
          onMore={onMore}
        />
      ))}
    </View>
  );
}
