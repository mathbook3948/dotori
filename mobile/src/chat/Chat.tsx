import { Ionicons } from "@expo/vector-icons";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
} from "react";
import { BlurTargetView } from "expo-blur";
import {
  FlatList,
  Pressable,
  RefreshControl,
  View,
  useWindowDimensions,
  type LayoutChangeEvent,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { GestureDetector, usePanGesture } from "react-native-gesture-handler";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import {
  SafeAreaView,
  useSafeAreaInsets,
} from "react-native-safe-area-context";
import type { Line, Quote } from "../link/link";
import { palettes, placed, spacing, useScheme } from "../theme";
import { words } from "../words";
import { tick } from "../feel";
import { CardView } from "./CardView";
import { ChatHead } from "./ChatHead";
import { ChatLine } from "./ChatLine";
import { Composer } from "./Composer";
import { LineMenu } from "./LineMenu";
import { JobSheet } from "./JobSheet";
import { Places, useSiding } from "./Places";
import { ChatFoot } from "./ChatFoot";
import {
  AWAY_FROM_LATEST,
  EXPAND_MS,
  GLASS,
  TOUCHES_STEER,
  FOLLOW_SLACK,
  ICON,
  KEEPS_PLACE,
  PLACES_SHARE,
  PLACES_WIDTH,
  WINDOW,
  RISE,
  SHOWN_FIRST,
  SHOWN_MORE,
  sheets,
} from "./look";
import { Glass } from "./Glass";
import { quotedLine } from "./quote";
import { runs, waitsOnOwner, type Frame, type Item, type Point } from "./store";
import { connection } from "../pc";
import { chat } from ".";
import { STAY_STILL } from "./pull";
import { START_SLIDE } from "./slide";

const EXPAND = {
  duration: EXPAND_MS,
  easing: Easing.bezier(0.42, 0, 0.58, 1),
};

export function Chat() {
  const {
    lines,
    items,
    record,
    cards,
    replying,
    held,
    sought,
    working,
    days,
    drafts,
    tooLarge,
    pictures,
    rooms,
    jobs,
    opened,
    clock,
  } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const running = cards.flatMap((card) =>
    card.kind === "job" && runs(card.job, jobs.get(card.job.id))
      ? [card.job.id]
      : [],
  );
  const openedJob = cards
    .flatMap((card) => (card.kind === "job" ? [card.job] : []))
    .find((job) => job.id === opened);
  const { phase, pulling } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const asking = cards.some(waitsOnOwner);
  const thinking = working && phase === "open" && !asking;
  const scheme = useScheme();
  const insets = useSafeAreaInsets();
  const styles = sheets[scheme];
  const list = useRef<FlatList<Item>>(null);
  const behind = useRef<ComponentRef<typeof View>>(null);
  const area = useRef<ComponentRef<typeof View>>(null);
  const following = useRef(true);
  const steered = useRef(false);
  const owed = useRef(false);
  const mayCoast = useRef(false);
  const contentHeight = useRef(0);
  const viewHeight = useRef(0);
  const offset = useRef(Number.POSITIVE_INFINITY);
  const settled = useRef(false);
  const marked = useRef("");
  const loading = useRef(false);
  const seeking = useRef<string | null>(null);
  const [onScreen, setOnScreen] = useState(false);
  const [top, setTop] = useState<string | null>(null);
  const [away, setAway] = useState(false);
  const [known, setKnown] = useState(0);
  const recorded = useRef(0);
  const reseated = useRef(0);
  if (known !== record) {
    setKnown(record);
    if (!away) {
      setTop(items[Math.max(0, items.length - SHOWN_FIRST)]?.id ?? null);
    }
  }
  const kept = top === null ? -1 : items.findIndex((item) => item.id === top);
  const from = kept >= 0 ? kept : Math.max(0, items.length - SHOWN_FIRST);
  const shownItems = from === 0 ? items : items.slice(from);
  const [under, setUnder] = useState(0);
  const [over, setOver] = useState(0);
  const { width } = useWindowDimensions();
  const siding = useSiding(Math.min(PLACES_WIDTH, width * PLACES_SHARE));
  const sliding = usePanGesture({
    runOnJS: true,
    enabled: !siding.open && held === null,
    activeOffsetX: START_SLIDE,
    failOffsetX: -START_SLIDE,
    failOffsetY: [-STAY_STILL, STAY_STILL],
    hitSlop: { bottom: -under },
    onUpdate(event) {
      siding.dragged(event.translationX);
    },
    onDeactivate(event) {
      siding.dropped(event.translationX, event.velocityX, event.canceled);
    },
  });
  const latest = useSharedValue(0);
  const aimed = useRef(false);
  const latestShown = useAnimatedStyle(() => ({
    opacity: GLASS ? 1 : latest.get(),
    transform: [{ translateY: (1 - latest.get()) * RISE }],
  }));
  const latestFace = useAnimatedStyle(() => ({
    opacity: GLASS ? latest.get() : 1,
  }));

  function toEnd(animated: boolean) {
    const end = Math.max(0, contentHeight.current - viewHeight.current);
    if (animated) {
      mayCoast.current = false;
    } else {
      offset.current = end;
    }
    list.current?.scrollToOffset({ offset: end, animated });
  }

  function scrolled(event: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, contentSize, layoutMeasurement } = event.nativeEvent;
    offset.current = contentOffset.y;
    const left =
      contentSize.height - layoutMeasurement.height - contentOffset.y;
    if (reseated.current !== record) {
      reseated.current = record;
      if (following.current && !steered.current && left > FOLLOW_SLACK) {
        toEnd(false);
        return;
      }
    }
    if (left <= FOLLOW_SLACK) {
      following.current = true;
    } else if (steered.current) {
      following.current = false;
    }
    const far = left > AWAY_FROM_LATEST;
    if (far !== aimed.current) {
      aimed.current = far;
      latest.set(withTiming(far ? 1 : 0, EXPAND));
    }
    setAway(far);
  }

  function follow(animated: boolean) {
    if (steered.current) {
      owed.current = true;
    } else {
      toEnd(animated);
    }
  }

  function settleOwed() {
    if (owed.current) {
      owed.current = false;
      const end = contentHeight.current - viewHeight.current;
      if (following.current && offset.current < end - FOLLOW_SLACK) {
        toEnd(true);
      }
    }
  }

  function steering() {
    steered.current = true;
    mayCoast.current = false;
  }

  function lifted() {
    steered.current = false;
    mayCoast.current = true;
    settleOwed();
  }

  function coasting() {
    if (mayCoast.current) {
      mayCoast.current = false;
      steered.current = true;
    }
  }

  function letGo() {
    steered.current = false;
    mayCoast.current = false;
    settleOwed();
  }

  function seek() {
    const id = seeking.current;
    const index = shownItems.findIndex((item) => item.id === id);
    if (id !== null && index >= 0) {
      seeking.current = null;
      list.current?.scrollToIndex({ index, animated: true, viewPosition: 0.5 });
    }
  }

  function settle() {
    if (
      !settled.current &&
      shownItems.length > 0 &&
      over > 0 &&
      under > 0 &&
      contentHeight.current > 0 &&
      viewHeight.current > 0
    ) {
      toEnd(false);
      settled.current = true;
      if (top === null) {
        setTop(shownItems[0]?.id ?? null);
      }
      setOnScreen(true);
    }
  }

  function grew(_width: number, height: number) {
    const before = contentHeight.current;
    contentHeight.current = height;
    const mark = `${shownItems.at(-1)?.id ?? ""}|${String(thinking)}`;
    const caught = record !== recorded.current;
    recorded.current = record;
    reseated.current = record;
    const arrived = settled.current && !caught && mark !== marked.current;
    marked.current = mark;
    if (shownItems.length === 0) {
      settled.current = false;
      offset.current = Number.POSITIVE_INFINITY;
      setOnScreen(false);
      setTop(null);
      return;
    }
    const loaded = loading.current;
    loading.current = false;
    if (!loaded && following.current) {
      follow(arrived && height > before);
    }
    seek();
    settle();
  }

  function resized(event: LayoutChangeEvent) {
    viewHeight.current = event.nativeEvent.layout.height;
    if (following.current) {
      follow(false);
    }
    settle();
  }

  function more() {
    if (
      !settled.current ||
      from === 0 ||
      loading.current ||
      offset.current > viewHeight.current
    ) {
      return;
    }
    loading.current = true;
    setTop(items[Math.max(0, from - SHOWN_MORE)]?.id ?? null);
  }

  function hold(line: Line, frame: Frame, touch: Point) {
    area.current?.measureInWindow((x, y, width, height) => {
      chat.hold({ line, frame, touch, room: { x, y, width, height } });
    });
  }

  function openMenu() {
    tick();
    siding.show();
  }

  function pulled() {
    void connection.refresh();
  }

  function toLatest() {
    following.current = true;
    toEnd(true);
  }

  function toQuoted(quote: Quote) {
    const target = quotedLine(lines, quote);
    const index = items.findIndex((item) => item.id === target?.id);
    if (target !== null && target !== undefined && index >= 0) {
      following.current = false;
      chat.seek(target.id);
      seeking.current = target.id;
      if (index < from) {
        setTop(items[Math.max(0, index - SHOWN_MORE)]?.id ?? null);
      } else {
        seek();
      }
    }
  }

  return (
    <SafeAreaView
      testID="screen"
      style={styles.screen}
      edges={["left", "right"]}
    >
      <KeyboardAvoidingView
        behavior="padding"
        keyboardVerticalOffset={-insets.bottom}
        style={styles.screen}
      >
        <GestureDetector gesture={sliding}>
          <View ref={area} style={styles.lineArea}>
            <BlurTargetView ref={behind} style={styles.lineList}>
              <FlatList
                ref={list}
                testID="lines"
                style={[styles.lineList, onScreen ? null : styles.unplaced]}
                data={shownItems}
                initialNumToRender={
                  KEEPS_PLACE ? SHOWN_FIRST : shownItems.length
                }
                windowSize={
                  KEEPS_PLACE ? undefined : Math.max(WINDOW, shownItems.length)
                }
                onStartReached={more}
                onStartReachedThreshold={1}
                maintainVisibleContentPosition={
                  KEEPS_PLACE ? { minIndexForVisible: 0 } : undefined
                }
                scrollsToTop={false}
                keyExtractor={(item) => item.id}
                renderItem={({ item }) =>
                  item.kind === "line" ? (
                    <ChatLine
                      line={item.line}
                      day={days.get(item.line.id) ?? null}
                      pictures={pictures}
                      rooms={rooms}
                      flash={sought?.line === item.line.id ? sought : null}
                      styles={styles}
                      scheme={scheme}
                      onQuote={toQuoted}
                      onHold={hold}
                    />
                  ) : (
                    <CardView
                      card={item.card}
                      last={item.id === items.at(-1)?.id}
                      styles={styles}
                      scheme={scheme}
                    />
                  )
                }
                onScroll={scrolled}
                onScrollBeginDrag={steering}
                onScrollEndDrag={lifted}
                onMomentumScrollBegin={coasting}
                onMomentumScrollEnd={letGo}
                onTouchMove={TOUCHES_STEER ? steering : undefined}
                onTouchEnd={TOUCHES_STEER ? letGo : undefined}
                onTouchCancel={TOUCHES_STEER ? letGo : undefined}
                onContentSizeChange={grew}
                onLayout={resized}
                scrollEventThrottle={64}
                automaticallyAdjustsScrollIndicatorInsets={false}
                scrollIndicatorInsets={{ top: over, bottom: under }}
                onScrollToIndexFailed={(failed) =>
                  list.current?.scrollToOffset({
                    offset: failed.averageItemLength * failed.index,
                    animated: true,
                  })
                }
                ListHeaderComponent={<View style={placed({ height: over })} />}
                ListFooterComponent={
                  <>
                    <ChatFoot
                      thinking={thinking}
                      styles={styles}
                      scheme={scheme}
                    />
                    <View style={placed({ height: under })} />
                  </>
                }
                refreshControl={
                  <RefreshControl
                    refreshing={pulling}
                    onRefresh={pulled}
                    tintColor={palettes[scheme].muted}
                    colors={[palettes[scheme].muted]}
                    progressBackgroundColor={palettes[scheme].surface}
                    progressViewOffset={over}
                  />
                }
                keyboardDismissMode="interactive"
                keyboardShouldPersistTaps="handled"
                contentContainerStyle={styles.lines}
              />
            </BlurTargetView>
            <View
              style={[styles.headFade, placed({ height: over })]}
              pointerEvents="none"
            />
            <SafeAreaView
              edges={["top"]}
              style={styles.headFloat}
              pointerEvents="box-none"
              onLayout={(event) => setOver(event.nativeEvent.layout.height)}
            >
              <View pointerEvents="box-none">
                <ChatHead
                  styles={styles}
                  scheme={scheme}
                  running={running}
                  behind={behind}
                />
                <View style={styles.menuSpot}>
                  <Glass
                    styles={styles}
                    scheme={scheme}
                    shape="roundButton"
                    interactive
                    behind={behind}
                  >
                    <Pressable
                      testID="menu"
                      accessibilityRole="button"
                      accessibilityLabel={words.menu}
                      accessibilityState={{ expanded: siding.open }}
                      onPress={openMenu}
                      style={styles.roundPress}
                    >
                      <Ionicons
                        name="menu"
                        size={ICON}
                        color={palettes[scheme].text}
                      />
                    </Pressable>
                  </Glass>
                </View>
              </View>
            </SafeAreaView>
            <Animated.View
              testID="to-latest-place"
              pointerEvents={away ? "box-none" : "none"}
              accessibilityElementsHidden={!away}
              importantForAccessibility={away ? "auto" : "no-hide-descendants"}
              style={[
                styles.toLatest,
                placed({ bottom: under + spacing.md }),
                latestShown,
              ]}
            >
              <Glass
                styles={styles}
                scheme={scheme}
                shape="toLatestButton"
                shown={away}
                interactive
                behind={behind}
              >
                <Pressable
                  testID="to-latest"
                  disabled={!away}
                  accessibilityRole="button"
                  accessibilityLabel={words.toLatest}
                  onPress={toLatest}
                  style={styles.toLatestPress}
                >
                  <Animated.View pointerEvents="none" style={latestFace}>
                    <Ionicons
                      name="chevron-down"
                      size={ICON}
                      color={palettes[scheme].text}
                    />
                  </Animated.View>
                </Pressable>
              </Glass>
            </Animated.View>
            <SafeAreaView
              edges={["bottom"]}
              style={styles.composerFloat}
              onLayout={(event) => setUnder(event.nativeEvent.layout.height)}
            >
              <Composer
                replying={replying}
                drafts={drafts}
                tooLarge={tooLarge}
                ready={phase === "open"}
                behind={behind}
                styles={styles}
                scheme={scheme}
              />
            </SafeAreaView>
          </View>
        </GestureDetector>
      </KeyboardAvoidingView>
      <Places styles={styles} scheme={scheme} siding={siding} behind={behind} />
      {openedJob === undefined ? null : (
        <JobSheet
          job={openedJob}
          now={jobs.get(openedJob.id)}
          clock={clock}
          styles={styles}
          scheme={scheme}
        />
      )}
      {held === null ? null : (
        <LineMenu
          held={held}
          styles={styles}
          scheme={scheme}
          behind={behind}
          onQuote={toQuoted}
        />
      )}
    </SafeAreaView>
  );
}
