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
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import type { Quote } from "../link/link";
import { palettes, placed, spacing, useScheme } from "../theme";
import { words } from "../words";
import { CardView } from "./CardView";
import { ChatHead } from "./ChatHead";
import { ChatLine } from "./ChatLine";
import { Composer } from "./Composer";
import { LineMenu } from "./LineMenu";
import { JobSheet } from "./JobSheet";
import { Places } from "./Places";
import { ChatFoot } from "./ChatFoot";
import {
  AWAY_FROM_LATEST,
  EXPAND_MS,
  GLASS,
  TOUCHES_STEER,
  FOLLOW_SLACK,
  ICON,
  RISE,
  sheets,
} from "./look";
import { Glass } from "./Glass";
import { quotedLine } from "./quote";
import { runs, waitsOnOwner, type Item } from "./store";
import { connection } from "../pc";
import { chat } from ".";

const EXPAND = {
  duration: EXPAND_MS,
  easing: Easing.bezier(0.42, 0, 0.58, 1),
};

export function Chat() {
  const {
    lines,
    items,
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
  const styles = sheets[scheme];
  const list = useRef<FlatList<Item>>(null);
  const behind = useRef<ComponentRef<typeof View>>(null);
  const following = useRef(true);
  const steered = useRef(false);
  const contentHeight = useRef(0);
  const viewHeight = useRef(0);
  const shown = useRef(false);
  const [away, setAway] = useState(false);
  const [placesAt, setPlacesAt] = useState<number | null>(null);
  const [under, setUnder] = useState(0);
  const [over, setOver] = useState(0);
  const latest = useSharedValue(0);
  const aimed = useRef(false);
  const latestShown = useAnimatedStyle(() => ({
    opacity: GLASS ? 1 : latest.get(),
    transform: [{ translateY: (1 - latest.get()) * RISE }],
  }));
  const latestFace = useAnimatedStyle(() => ({
    opacity: GLASS ? latest.get() : 1,
  }));

  function scrolled(event: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, contentSize, layoutMeasurement } = event.nativeEvent;
    const left =
      contentSize.height - layoutMeasurement.height - contentOffset.y;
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

  function steering() {
    steered.current = true;
  }

  function letGo() {
    steered.current = false;
  }

  function letGoUnflung(event: NativeSyntheticEvent<NativeScrollEvent>) {
    if ((event.nativeEvent.velocity?.y ?? 0) === 0) {
      letGo();
    }
  }

  function toEnd(animated: boolean) {
    list.current?.scrollToOffset({
      offset: Math.max(0, contentHeight.current - viewHeight.current),
      animated,
    });
  }

  function grew(_width: number, height: number) {
    contentHeight.current = height;
    if (following.current) {
      toEnd(shown.current);
      shown.current = true;
    }
  }

  function resized(event: LayoutChangeEvent) {
    viewHeight.current = event.nativeEvent.layout.height;
    if (following.current) {
      toEnd(false);
    }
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
      list.current?.scrollToIndex({ index, animated: true, viewPosition: 0.5 });
    }
  }

  return (
    <SafeAreaView
      testID="screen"
      style={styles.screen}
      edges={["left", "right", "bottom"]}
    >
      <KeyboardAvoidingView behavior="padding" style={styles.screen}>
        <View style={styles.lineArea}>
          <BlurTargetView ref={behind} style={styles.lineList}>
            <FlatList
              ref={list}
              testID="lines"
              style={styles.lineList}
              data={items}
              keyExtractor={(item) => item.id}
              renderItem={({ item }) =>
                item.kind === "line" ? (
                  <ChatLine
                    line={item.line}
                    day={days.get(item.line.id) ?? null}
                    pictures={pictures}
                    flash={sought?.line === item.line.id ? sought : null}
                    styles={styles}
                    scheme={scheme}
                    onQuote={toQuoted}
                  />
                ) : (
                  <CardView
                    card={item.card}
                    last={item.id === items.at(-1)?.id}
                    rooms={rooms}
                    styles={styles}
                    scheme={scheme}
                  />
                )
              }
              onScroll={scrolled}
              onScrollBeginDrag={steering}
              onScrollEndDrag={letGoUnflung}
              onMomentumScrollEnd={letGo}
              onTouchMove={TOUCHES_STEER ? steering : undefined}
              onTouchEnd={TOUCHES_STEER ? letGo : undefined}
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
              ListFooterComponent={
                <ChatFoot thinking={thinking} styles={styles} scheme={scheme} />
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
              contentContainerStyle={[
                styles.lines,
                placed({ paddingTop: over, paddingBottom: under }),
              ]}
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
            <ChatHead
              styles={styles}
              scheme={scheme}
              onOpen={setPlacesAt}
              running={running}
            />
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
          <View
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
          </View>
        </View>
      </KeyboardAvoidingView>
      {placesAt === null ? null : (
        <Places
          styles={styles}
          scheme={scheme}
          under={placesAt}
          onClose={() => setPlacesAt(null)}
        />
      )}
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
          onQuote={toQuoted}
        />
      )}
    </SafeAreaView>
  );
}
