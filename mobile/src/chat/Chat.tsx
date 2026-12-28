import { Ionicons } from "@expo/vector-icons";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type Ref,
  type RefObject,
} from "react";
import { BlurTargetView } from "expo-blur";
import {
  FlatList,
  Pressable,
  RefreshControl,
  Text,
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
import type { Job, JobNow, Line, Quote, Room, TopicInfo } from "../link/link";
import { palettes, placed, spacing, useScheme, type Scheme } from "../theme";
import { filled, words } from "../words";
import { tick } from "../feel";
import { CardView } from "./CardView";
import { ChatHead } from "./ChatHead";
import { ChatLine } from "./ChatLine";
import { TopicHead } from "./OriginHead";
import { Composer } from "./Composer";
import { LineMenu } from "./LineMenu";
import { PictureView } from "./PictureView";
import { JobSheet } from "./JobSheet";
import { Places, useSiding, type Siding } from "./Places";
import { ChatFoot } from "./ChatFoot";
import {
  EXPAND_MS,
  GLASS,
  TOUCHES_STEER,
  ICON,
  KEEPS_PLACE,
  PLACES_SHARE,
  PLACES_WIDTH,
  WINDOW,
  RISE,
  sheets,
  type Sheet,
} from "./look";
import { Glass } from "./Glass";
import { GlassButton } from "./GlassButton";
import {
  SHOWN_FIRST,
  beginCoast,
  beginSteer,
  createTrack,
  endDrag,
  endSteer,
  handleContentSize,
  handleResize,
  handleScroll,
  jumpToItem,
  jumpToLatest,
  jumpToQuoted,
  loadOlder,
  sliceItems,
  type ScrollPort,
  type ScrollTrack,
} from "./follow";
import {
  activeTopicName,
  hasOtherUnreadTopic,
  lastOwn,
  waitingIds,
  type Frame,
  type Held,
  type Item,
  type Looked,
  type Point,
  type Sought,
} from "./store";
import { connection } from "../pc";
import { chat } from ".";
import { STAY_STILL } from "./pull";
import { START_SLIDE } from "./slide";

const EXPAND = {
  duration: EXPAND_MS,
  easing: Easing.bezier(0.42, 0, 0.58, 1),
};

type LatestValue = ReturnType<typeof useSharedValue<number>>;

function ChatRow({
  item,
  lastId,
  days,
  pictures,
  rooms,
  sought,
  styles,
  scheme,
  onQuote,
  onHold,
}: {
  readonly item: Item;
  readonly lastId: string | undefined;
  readonly days: ReadonlyMap<string, string>;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly sought: Sought | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
  readonly onHold: (line: Line, frame: Frame, touch: Point) => void;
}) {
  if (item.kind === "line") {
    return (
      <ChatLine
        line={item.line}
        from={item.head}
        day={days.get(item.line.id) ?? null}
        pictures={pictures}
        rooms={rooms}
        flash={sought?.line === item.line.id ? sought : null}
        styles={styles}
        scheme={scheme}
        onQuote={onQuote}
        onHold={onHold}
      />
    );
  }
  return (
    <>
      {item.head === null ? null : (
        <TopicHead from={item.head} styles={styles} scheme={scheme} />
      )}
      <CardView
        card={item.card}
        last={item.id === lastId}
        styles={styles}
        scheme={scheme}
      />
    </>
  );
}

function ChatTop({
  over,
  topicName,
  topicUnread,
  styles,
  scheme,
  expanded,
  behind,
  onOpenMenu,
  onMeasured,
}: {
  readonly over: number;
  readonly topicName: string | null;
  readonly topicUnread: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly expanded: boolean;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onOpenMenu: () => void;
  readonly onMeasured: (height: number) => void;
}) {
  return (
    <>
      <View
        style={[styles.headFade, placed({ height: over })]}
        pointerEvents="none"
      />
      <SafeAreaView
        edges={["top"]}
        style={styles.headFloat}
        pointerEvents="box-none"
        onLayout={(event) => onMeasured(event.nativeEvent.layout.height)}
      >
        <View pointerEvents="box-none">
          <ChatHead
            topicName={topicName}
            styles={styles}
            scheme={scheme}
            behind={behind}
          />
          <View style={styles.menuSpot}>
            <GlassButton
              testID="menu"
              label={words.menu}
              icon="menu"
              scheme={scheme}
              onPress={onOpenMenu}
              expanded={expanded}
              behind={behind}
            />
            {topicUnread ? (
              <View
                testID="topic-unread"
                pointerEvents="none"
                style={styles.topicDot}
              />
            ) : null}
          </View>
        </View>
      </SafeAreaView>
    </>
  );
}

const SEEN = { itemVisiblePercentThreshold: 50 } as const;

type Watched = {
  readonly viewableItems: readonly { readonly item: Item }[];
};

function ToWaitingButton({
  count,
  styles,
  scheme,
  behind,
  onPress,
}: {
  readonly count: number;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onPress: () => void;
}) {
  return (
    <Glass
      styles={styles}
      scheme={scheme}
      shape="waitingPill"
      interactive
      behind={behind}
    >
      <Pressable
        testID="to-waiting"
        accessibilityRole="button"
        onPress={onPress}
        style={styles.waitingPillPress}
      >
        <Text style={styles.waitingPillText}>
          {filled(words.waitingCards, { count: String(count) })}
        </Text>
      </Pressable>
    </Glass>
  );
}

function ToLatestButton({
  away,
  alone,
  latest,
  styles,
  scheme,
  behind,
  onPress,
}: {
  readonly away: boolean;
  readonly alone: boolean;
  readonly latest: LatestValue;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onPress: () => void;
}) {
  const latestShown = useAnimatedStyle(() => ({
    opacity: GLASS ? 1 : latest.get(),
    transform: [{ translateY: (1 - latest.get()) * RISE }],
  }));
  const latestFace = useAnimatedStyle(() => ({
    opacity: GLASS ? latest.get() : 1,
  }));

  return (
    <Animated.View
      testID="to-latest-place"
      pointerEvents={away ? "box-none" : "none"}
      accessibilityElementsHidden={!away}
      importantForAccessibility={away ? "auto" : "no-hide-descendants"}
      style={[alone || away ? null : styles.gone, latestShown]}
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
          onPress={onPress}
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
  );
}

function ChatJumps({
  items,
  seen,
  away,
  under,
  latest,
  styles,
  scheme,
  behind,
  onWaiting,
  onLatest,
}: {
  readonly items: readonly Item[];
  readonly seen: ReadonlySet<string> | null;
  readonly away: boolean;
  readonly under: number;
  readonly latest: LatestValue;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onWaiting: (id: string) => void;
  readonly onLatest: () => void;
}) {
  const hidden =
    seen === null ? [] : waitingIds(items).filter((id) => !seen.has(id));
  const first = hidden[0];

  return (
    <View
      pointerEvents="box-none"
      style={[styles.chatFoot, placed({ bottom: under + spacing.md })]}
    >
      {first === undefined ? null : (
        <ToWaitingButton
          count={hidden.length}
          styles={styles}
          scheme={scheme}
          behind={behind}
          onPress={() => onWaiting(first)}
        />
      )}
      <ToLatestButton
        away={away}
        alone={first === undefined}
        latest={latest}
        styles={styles}
        scheme={scheme}
        behind={behind}
        onPress={onLatest}
      />
    </View>
  );
}

function ChatOverlays({
  siding,
  openedJob,
  jobs,
  stoppingJobs,
  clock,
  held,
  looked,
  connected,
  topic,
  topics,
  defaultUnread,
  styles,
  scheme,
  behind,
  onQuote,
}: {
  readonly siding: Siding;
  readonly openedJob: Job | undefined;
  readonly jobs: ReadonlyMap<string, JobNow>;
  readonly stoppingJobs: ReadonlySet<string>;
  readonly clock: number;
  readonly held: Held | null;
  readonly looked: Looked | null;
  readonly connected: boolean;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onQuote: (quote: Quote) => void;
}) {
  return (
    <>
      <Places
        styles={styles}
        scheme={scheme}
        siding={siding}
        behind={behind}
        connected={connected}
        topic={topic}
        topics={topics}
        defaultUnread={defaultUnread}
      />
      {openedJob === undefined ? null : (
        <JobSheet
          job={openedJob}
          now={jobs.get(openedJob.id)}
          stopping={stoppingJobs.has(openedJob.id)}
          clock={clock}
          styles={styles}
          scheme={scheme}
        />
      )}
      {looked === null ? null : (
        <PictureView
          looked={looked}
          styles={styles}
          scheme={scheme}
          behind={behind}
        />
      )}
      {held === null ? null : (
        <LineMenu
          held={held}
          styles={styles}
          scheme={scheme}
          behind={behind}
          onQuote={onQuote}
        />
      )}
    </>
  );
}

function ChatFeed({
  ref,
  shownItems,
  lastId,
  onScreen,
  over,
  under,
  thinking,
  pulling,
  days,
  pictures,
  rooms,
  sought,
  styles,
  scheme,
  onStartReached,
  onSeen,
  onScroll,
  onBeginSteer,
  onEndDrag,
  onBeginCoast,
  onEndSteer,
  onContentSizeChange,
  onLayout,
  onScrollToIndexFailed,
  onRefresh,
  onQuote,
  onHold,
}: {
  readonly ref: Ref<FlatList<Item>>;
  readonly shownItems: readonly Item[];
  readonly lastId: string | undefined;
  readonly onScreen: boolean;
  readonly over: number;
  readonly under: number;
  readonly thinking: boolean;
  readonly pulling: boolean;
  readonly days: ReadonlyMap<string, string>;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly sought: Sought | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onStartReached: () => void;
  readonly onSeen: (seen: ReadonlySet<string>) => void;
  readonly onScroll: (event: NativeSyntheticEvent<NativeScrollEvent>) => void;
  readonly onBeginSteer: () => void;
  readonly onEndDrag: () => void;
  readonly onBeginCoast: () => void;
  readonly onEndSteer: () => void;
  readonly onContentSizeChange: (width: number, height: number) => void;
  readonly onLayout: (event: LayoutChangeEvent) => void;
  readonly onScrollToIndexFailed: (info: {
    readonly averageItemLength: number;
    readonly index: number;
  }) => void;
  readonly onRefresh: () => void;
  readonly onQuote: (quote: Quote) => void;
  readonly onHold: (line: Line, frame: Frame, touch: Point) => void;
}) {
  function saw({ viewableItems }: Watched) {
    onSeen(new Set(viewableItems.map(({ item }) => item.id)));
  }

  return (
    <FlatList
      ref={ref}
      viewabilityConfig={SEEN}
      onViewableItemsChanged={saw}
      testID="lines"
      style={[styles.lineList, onScreen ? null : styles.unplaced]}
      data={shownItems}
      initialNumToRender={KEEPS_PLACE ? SHOWN_FIRST : shownItems.length}
      windowSize={KEEPS_PLACE ? undefined : Math.max(WINDOW, shownItems.length)}
      onStartReached={onStartReached}
      onStartReachedThreshold={1}
      maintainVisibleContentPosition={
        KEEPS_PLACE ? { minIndexForVisible: 0 } : undefined
      }
      scrollsToTop={false}
      keyExtractor={(item) => item.id}
      renderItem={({ item }) => (
        <ChatRow
          item={item}
          lastId={lastId}
          days={days}
          pictures={pictures}
          rooms={rooms}
          sought={sought}
          styles={styles}
          scheme={scheme}
          onQuote={onQuote}
          onHold={onHold}
        />
      )}
      onScroll={onScroll}
      onScrollBeginDrag={onBeginSteer}
      onScrollEndDrag={onEndDrag}
      onMomentumScrollBegin={onBeginCoast}
      onMomentumScrollEnd={onEndSteer}
      onTouchMove={TOUCHES_STEER ? onBeginSteer : undefined}
      onTouchEnd={TOUCHES_STEER ? onEndSteer : undefined}
      onTouchCancel={TOUCHES_STEER ? onEndSteer : undefined}
      onContentSizeChange={onContentSizeChange}
      onLayout={onLayout}
      scrollEventThrottle={64}
      automaticallyAdjustsScrollIndicatorInsets={false}
      scrollIndicatorInsets={{ top: over, bottom: under }}
      onScrollToIndexFailed={onScrollToIndexFailed}
      ListHeaderComponent={<View style={placed({ height: over })} />}
      ListFooterComponent={
        <>
          <ChatFoot thinking={thinking} styles={styles} scheme={scheme} />
          <View style={placed({ height: under })} />
        </>
      }
      refreshControl={
        <RefreshControl
          refreshing={pulling}
          onRefresh={onRefresh}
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
  );
}

export function Chat() {
  const {
    lines,
    items,
    record,
    cards,
    replying,
    held,
    looked,
    sought,
    working,
    waitsOnOwner,
    days,
    drafts,
    tooLarge,
    pictures,
    rooms,
    jobs,
    stoppingJobs,
    opened,
    clock,
    topic,
    topics,
    defaultUnread,
  } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const topicName = activeTopicName(topic, topics);
  const topicUnread = hasOtherUnreadTopic(topic, topics, defaultUnread);
  const openedJob = cards
    .flatMap((card) => (card.kind === "job" ? [card.job] : []))
    .find((job) => job.id === opened);
  const { phase, pulling } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const thinking = working && phase === "open" && !waitsOnOwner;
  const scheme = useScheme();
  const insets = useSafeAreaInsets();
  const styles = sheets[scheme];
  const list = useRef<FlatList<Item>>(null);
  const behind = useRef<ComponentRef<typeof View>>(null);
  const area = useRef<ComponentRef<typeof View>>(null);
  const track = useRef<ScrollTrack | null>(null);
  const [onScreen, setOnScreen] = useState(false);
  const [top, setTop] = useState<string | null>(null);
  const [away, setAway] = useState(false);
  const [seen, setSeen] = useState<ReadonlySet<string> | null>(null);
  const [shownTopic, setShownTopic] = useState<string | null>(null);
  const [known, setKnown] = useState(0);
  const topicChanged = shownTopic !== topic;
  if (topicChanged) {
    setShownTopic(topic);
    setAway(false);
    setTop(items[Math.max(0, items.length - SHOWN_FIRST)]?.id ?? null);
  }
  if (known !== record) {
    setKnown(record);
    if (!away || topicChanged) {
      setTop(items[Math.max(0, items.length - SHOWN_FIRST)]?.id ?? null);
    }
  }
  const { from, shownItems } = sliceItems(items, top);
  const [under, setUnder] = useState(0);
  const [over, setOver] = useState(0);
  const { width } = useWindowDimensions();
  const siding = useSiding(Math.min(PLACES_WIDTH, width * PLACES_SHARE));
  const sliding = usePanGesture({
    runOnJS: true,
    enabled: !siding.open && held === null && looked === null,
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

  function currentTrack(): ScrollTrack {
    if (track.current === null) {
      track.current = createTrack();
    }
    return track.current;
  }

  function port(): ScrollPort {
    return {
      scrollToOffset: (offset, animated) =>
        list.current?.scrollToOffset({ offset, animated }),
      scrollToIndex: (index) =>
        list.current?.scrollToIndex({
          index,
          animated: true,
          viewPosition: 0.5,
        }),
      showLatest: (far) => latest.set(withTiming(far ? 1 : 0, EXPAND)),
      setAway,
      setOnScreen,
      setTop,
    };
  }

  function scrolled(event: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, contentSize, layoutMeasurement } = event.nativeEvent;
    handleScroll(
      currentTrack(),
      port(),
      {
        offsetY: contentOffset.y,
        contentHeight: contentSize.height,
        viewHeight: layoutMeasurement.height,
      },
      record,
    );
  }

  function grew(_width: number, height: number) {
    handleContentSize(
      currentTrack(),
      port(),
      height,
      shownItems,
      thinking,
      record,
      over,
      under,
      top,
      topic,
    );
  }

  function resized(event: LayoutChangeEvent) {
    handleResize(
      currentTrack(),
      port(),
      event.nativeEvent.layout.height,
      shownItems,
      over,
      under,
      top,
    );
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

  function toItem(id: string) {
    tick();
    jumpToItem(currentTrack(), port(), items, shownItems, from, id);
  }

  function toQuoted(quote: Quote) {
    jumpToQuoted(
      currentTrack(),
      port(),
      lines,
      items,
      shownItems,
      from,
      quote,
      (id) => chat.seek(id),
    );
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
              <ChatFeed
                ref={list}
                shownItems={shownItems}
                lastId={lastOwn(items)?.id}
                onSeen={setSeen}
                onScreen={onScreen}
                over={over}
                under={under}
                thinking={thinking}
                pulling={pulling}
                days={days}
                pictures={pictures}
                rooms={rooms}
                sought={sought}
                styles={styles}
                scheme={scheme}
                onStartReached={() =>
                  loadOlder(currentTrack(), port(), items, from)
                }
                onScroll={scrolled}
                onBeginSteer={() => beginSteer(currentTrack())}
                onEndDrag={() => endDrag(currentTrack(), port())}
                onBeginCoast={() => beginCoast(currentTrack())}
                onEndSteer={() => endSteer(currentTrack(), port())}
                onContentSizeChange={grew}
                onLayout={resized}
                onScrollToIndexFailed={(failed) =>
                  list.current?.scrollToOffset({
                    offset: failed.averageItemLength * failed.index,
                    animated: true,
                  })
                }
                onRefresh={pulled}
                onQuote={toQuoted}
                onHold={hold}
              />
            </BlurTargetView>
            <ChatTop
              over={over}
              topicName={topicName}
              topicUnread={topicUnread}
              styles={styles}
              scheme={scheme}
              expanded={siding.open}
              behind={behind}
              onOpenMenu={openMenu}
              onMeasured={setOver}
            />
            <ChatJumps
              items={items}
              seen={seen}
              away={away}
              under={under}
              latest={latest}
              styles={styles}
              scheme={scheme}
              behind={behind}
              onWaiting={toItem}
              onLatest={() => jumpToLatest(currentTrack(), port())}
            />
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
      <ChatOverlays
        siding={siding}
        openedJob={openedJob}
        jobs={jobs}
        stoppingJobs={stoppingJobs}
        clock={clock}
        held={held}
        looked={looked}
        connected={phase === "open"}
        topic={topic}
        topics={topics}
        defaultUnread={defaultUnread}
        styles={styles}
        scheme={scheme}
        behind={behind}
        onQuote={toQuoted}
      />
    </SafeAreaView>
  );
}
