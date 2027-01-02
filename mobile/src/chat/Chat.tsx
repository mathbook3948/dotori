import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject,
} from "react";
import { BlurTargetView } from "expo-blur";
import { Pressable, Text, View, useWindowDimensions } from "react-native";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { GestureDetector } from "react-native-gesture-handler";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import {
  SafeAreaView,
  useSafeAreaInsets,
} from "react-native-safe-area-context";
import { usePanGesture } from "../fingers";
import { Icon } from "../page/Icon";
import type { Job, JobNow, Line, Quote, TopicInfo } from "../link/link";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import {
  palettes,
  placed,
  size,
  spacing,
  useScheme,
  type Scheme,
} from "../theme";
import { filled, words } from "../words";
import { tick } from "../feel";
import { DropRoom } from "./DropRoom";
import { ChatHead } from "./ChatHead";
import { Composer, type ComposerHandle } from "./Composer";
import { LineMenu } from "./LineMenu";
import { PictureView } from "./PictureView";
import { JobSheet } from "./JobSheet";
import { LongSheet } from "./LongSheet";
import { Strip } from "./Strip";
import { Places, useSiding, type Siding } from "./Places";
import {
  EXPAND_MS,
  GLASS,
  ICON,
  PLACES_SHARE,
  PLACES_WIDTH,
  RISE,
  type Sheet,
} from "./look";
import { useSheet } from "./desk";
import { Glass } from "./Glass";
import { GlassButton } from "./GlassButton";
import {
  UNHEARD,
  activeTopicName,
  hasOtherUnreadTopic,
  waitingIds,
  type Frame,
  type Held,
  type Item,
  type Looked,
  type Point,
  type Unfolded,
} from "./store";
import { connection } from "../pc";
import { liftSplash } from "../splash";
import { Stretch } from "../find/Stretch";
import { useStretch } from "../find/useStretch";
import { chat } from ".";
import { Talks, type TalkHandle } from "./Talks";
import { STAY_STILL } from "./pull";
import { START_SLIDE } from "./slide";

const EXPAND = {
  duration: EXPAND_MS,
  easing: Easing.bezier(0.42, 0, 0.58, 1),
};

type Watched = ReadonlyMap<string, ReadonlySet<string>>;

const WATCHED_MOST = 8;

type LatestValue = ReturnType<typeof useSharedValue<number>>;
type LatestOf = ReturnType<typeof useSharedValue<string>>;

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
  const wide = useWide();
  return (
    <>
      <View
        testID="head-cover"
        style={
          wide
            ? [styles.headCover, placed({ height: over + spacing.turn })]
            : [styles.headFade, placed({ height: over })]
        }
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
          {wide ? (
            <Strip
              unread={topicUnread}
              expanded={expanded}
              styles={styles}
              scheme={scheme}
              onOpenMenu={onOpenMenu}
            />
          ) : (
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
          )}
        </View>
      </SafeAreaView>
    </>
  );
}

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
  far,
  alone,
  of,
  latest,
  latestOf,
  styles,
  scheme,
  behind,
  onPress,
}: {
  readonly of: string;
  readonly latestOf: LatestOf;
  readonly away: boolean;
  readonly far: boolean;
  readonly alone: boolean;
  readonly latest: LatestValue;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onPress: () => void;
}) {
  const wide = useWide();
  const left = Number(away);
  const latestShown = useAnimatedStyle(() => {
    const now = latestOf.get() === of ? latest.get() : left;
    const up = far ? 1 : now;
    return {
      opacity: GLASS ? 1 : up,
      transform: [{ translateY: (1 - up) * RISE }],
    };
  });
  const latestFace = useAnimatedStyle(() => ({
    opacity: GLASS ? (latestOf.get() === of ? latest.get() : left) : 1,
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
            <Icon
              name={wide ? "arrow-down" : "chevron-down"}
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
  far,
  under,
  of,
  latest,
  latestOf,
  styles,
  scheme,
  behind,
  onWaiting,
  onLatest,
}: {
  readonly items: readonly Item[];
  readonly seen: ReadonlySet<string> | null;
  readonly away: boolean;
  readonly far: boolean;
  readonly under: number;
  readonly of: string;
  readonly latestOf: LatestOf;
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
        away={away || far}
        far={far}
        alone={first === undefined}
        of={of}
        latest={latest}
        latestOf={latestOf}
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
  unfolded,
  jobs,
  stoppingJobs,
  clock,
  held,
  looked,
  connected,
  topic,
  topics,
  defaultUnread,
  arranges,
  instructs,
  defaultInstructions,
  styles,
  scheme,
  behind,
  onQuote,
  onReply,
}: {
  readonly siding: Siding;
  readonly openedJob: Job | undefined;
  readonly unfolded: Unfolded | null;
  readonly jobs: ReadonlyMap<string, JobNow>;
  readonly stoppingJobs: ReadonlySet<string>;
  readonly clock: number;
  readonly held: Held | null;
  readonly looked: Looked | null;
  readonly connected: boolean;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly arranges: boolean;
  readonly instructs: boolean;
  readonly defaultInstructions: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onQuote: (quote: Quote) => void;
  readonly onReply: () => void;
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
        arranges={arranges}
        instructs={instructs}
        defaultInstructions={defaultInstructions}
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
      {unfolded === null ? null : (
        <LongSheet unfolded={unfolded} styles={styles} scheme={scheme} />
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
          onReply={onReply}
        />
      )}
    </>
  );
}

function watchedAfter(
  was: Watched,
  of: string,
  ids: ReadonlySet<string>,
): Watched {
  const others = [...was].filter(([id]) => id !== of);
  return new Map([...others.slice(1 - WATCHED_MOST), [of, ids]]);
}

function awayAfter(
  was: ReadonlySet<string>,
  from: string,
  far: boolean,
): ReadonlySet<string> {
  if (was.has(from) === far) {
    return was;
  }
  return new Set(
    far ? [...was, from] : [...was].filter((talk) => talk !== from),
  );
}

export function Chat() {
  const {
    id,
    leaving,
    kept,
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
    unfolded,
    clock,
    topic,
    topics,
    defaultUnread,
    arranges,
    instructs,
    defaultInstructions,
  } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const talk = { id, topic, lines, items, days, record, working };
  const shown = leaving ?? talk;
  const topicName = activeTopicName(shown.topic, topics);
  const topicUnread = hasOtherUnreadTopic(shown.topic, topics, defaultUnread);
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
  const styles = useSheet();
  const feed = useRef<TalkHandle>(null);
  const behind = useRef<ComponentRef<typeof View>>(null);
  const composer = useRef<ComposerHandle>(null);
  const area = useRef<ComponentRef<typeof View>>(null);
  const [away, setAway] = useState<ReadonlySet<string>>(new Set());
  const [seen, setSeen] = useState<Watched>(new Map());
  const [under, setUnder] = useState(0);
  const [over, setOver] = useState(0);
  const { width } = useWindowDimensions();
  const wide = useWide();
  const { stretch, toLatest, toItem, toQuoted } = useStretch(feed);
  const siding = useSiding(
    wide ? size.drawer : Math.min(PLACES_WIDTH, width * PLACES_SHARE),
    () => composer.current?.type(),
  );
  const sliding = usePanGesture({
    runOnJS: true,
    touchAction: "pan-y",
    enabled:
      !(wide && POINTED) && !siding.open && held === null && looked === null,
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
  const latestOf = useSharedValue(shown.id);

  function showLatest(of: string, far: boolean) {
    if (latestOf.get() !== of) {
      latestOf.set(of);
      latest.set(0);
    }
    latest.set(withTiming(far ? 1 : 0, EXPAND));
  }

  function arrived(arriving: string) {
    if (leaving !== null) {
      showLatest(leaving.id, false);
    }
    chat.arrived(arriving);
    if (arriving !== UNHEARD) {
      liftSplash();
    }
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

  function wentAway(from: string, far: boolean) {
    setAway((was) => awayAfter(was, from, far));
  }

  return (
    <SafeAreaView
      testID="screen"
      style={styles.screen}
      edges={["left", "right"]}
    >
      <DropRoom sheet={styles}>
        <KeyboardAvoidingView
          behavior="padding"
          keyboardVerticalOffset={-insets.bottom}
          style={styles.screen}
        >
          <GestureDetector gesture={sliding}>
            <View ref={area} style={styles.lineArea}>
              <BlurTargetView ref={behind} style={styles.talks}>
                <Talks
                  ref={feed}
                  talk={talk}
                  leaving={leaving}
                  kept={kept}
                  over={over}
                  under={under}
                  thinking={thinking}
                  pulling={pulling}
                  pictures={pictures}
                  rooms={rooms}
                  sought={sought}
                  styles={styles}
                  scheme={scheme}
                  onArrived={arrived}
                  onFar={showLatest}
                  onAway={wentAway}
                  onSeen={(of, ids) =>
                    setSeen((was) => watchedAfter(was, of, ids))
                  }
                  onHold={hold}
                  onQuote={toQuoted}
                />
                <Stretch
                  opened={stretch}
                  over={over}
                  under={under}
                  pictures={pictures}
                  rooms={rooms}
                  styles={styles}
                  scheme={scheme}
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
                items={shown.items}
                seen={seen.get(shown.id) ?? null}
                of={shown.id}
                away={away.has(shown.id)}
                far={stretch !== null}
                under={under}
                latest={latest}
                latestOf={latestOf}
                styles={styles}
                scheme={scheme}
                behind={behind}
                onWaiting={(item) => {
                  tick();
                  toItem(item);
                }}
                onLatest={toLatest}
              />
              <SafeAreaView
                edges={["bottom"]}
                style={styles.composerFloat}
                onLayout={(event) => setUnder(event.nativeEvent.layout.height)}
              >
                <Composer
                  ref={composer}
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
          unfolded={unfolded}
          jobs={jobs}
          stoppingJobs={stoppingJobs}
          clock={clock}
          held={held}
          looked={looked}
          connected={phase === "open"}
          topic={topic}
          topics={topics}
          defaultUnread={defaultUnread}
          arranges={arranges}
          instructs={instructs}
          defaultInstructions={defaultInstructions}
          styles={styles}
          scheme={scheme}
          behind={behind}
          onQuote={toQuoted}
          onReply={() => composer.current?.type()}
        />
      </DropRoom>
    </SafeAreaView>
  );
}
