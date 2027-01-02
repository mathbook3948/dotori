import {
  startTransition,
  useDeferredValue,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import {
  FlatList,
  RefreshControl,
  View,
  useWindowDimensions,
  type LayoutChangeEvent,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";
import type { Line, Quote, Room } from "../link/link";
import { connection } from "../pc";
import { useWide } from "../room";
import { sent } from "../sent";
import { stayPut } from "../staying/store";
import { palettes, placed, type Scheme } from "../theme";
import { CardView } from "./CardView";
import { ChatFoot } from "./ChatFoot";
import { ChatLine } from "./ChatLine";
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
  mayLoadOlder,
  shownFirst,
  sliceItems,
  topAfter,
  type ScrollPort,
  type ScrollTrack,
} from "./follow";
import { KEEPS_PLACE, OLDER, TOUCHES_STEER, WINDOW, type Sheet } from "./look";
import { TopicHead } from "./OriginHead";
import {
  lastOwn,
  type Frame,
  type Item,
  type Point,
  type Sought,
  type Talk,
} from "./store";
import { chat } from ".";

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

const SEEN = { itemVisiblePercentThreshold: 50 } as const;

type Watched = {
  readonly viewableItems: readonly { readonly item: Item }[];
};

function ChatFeed({
  ref,
  shownItems,
  lastId,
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
  readonly onStartReached: (() => void) | undefined;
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
  const wide = useWide();

  function saw({ viewableItems }: Watched) {
    onSeen(new Set(viewableItems.map(({ item }) => item.id)));
    sent.see(
      viewableItems.flatMap(({ item }) =>
        item.kind === "line" ? [item.line] : [],
      ),
    );
  }

  return (
    <FlatList
      ref={ref}
      viewabilityConfig={SEEN}
      onViewableItemsChanged={saw}
      testID="lines"
      style={styles.lineList}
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
      contentContainerStyle={wide ? styles.linesWide : styles.lines}
    />
  );
}

export type TalkHandle = {
  readonly toLatest: () => void;
  readonly toItem: (id: string) => void;
  readonly toQuoted: (quote: Quote) => void;
};

type Place = "shown" | "arriving" | "kept";

type Shown = {
  readonly handle: Ref<TalkHandle> | null;
  readonly talk: Talk;
  readonly place: Place;
  readonly over: number;
  readonly under: number;
  readonly thinking: boolean;
  readonly pulling: boolean;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly sought: Sought | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onArrived: (id: string) => void;
  readonly onFar: (id: string, far: boolean) => void;
  readonly onAway: (id: string, away: boolean) => void;
  readonly onSeen: (id: string, seen: ReadonlySet<string>) => void;
  readonly onHold: (line: Line, frame: Frame, touch: Point) => void;
  readonly onQuote: (quote: Quote) => void;
};

const HIDDEN = placed({ visibility: "hidden", contentVisibility: "hidden" });

const TALK_IDS = {
  shown: "talk",
  arriving: "talk-arriving",
  kept: "talk-kept",
} as const satisfies Record<Place, string>;

function TalkView({
  handle,
  talk,
  place,
  over,
  under,
  thinking,
  pulling,
  pictures,
  rooms,
  sought,
  styles,
  scheme,
  onArrived,
  onFar,
  onAway,
  onSeen,
  onHold,
  onQuote,
}: Shown) {
  const { id, lines, items, record, days } = talk;
  const list = useRef<FlatList<Item>>(null);
  const track = useRef<ScrollTrack | null>(null);
  const still = useRef<{ readonly older: () => void }>(null);
  const [top, setTop] = useState<string | null>(null);
  // react-doctor-disable-next-line react-doctor/rerender-state-only-in-handlers
  const [away, setAway] = useState(false);
  const [known, setKnown] = useState(0);
  const { height } = useWindowDimensions();
  const first = KEEPS_PLACE ? SHOWN_FIRST : shownFirst(height);
  if (known !== record) {
    setKnown(record);
    if (!away) {
      setTop(topAfter(items, top, first));
    }
  }
  const { from, shownItems } = sliceItems(items, top, first);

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
      showLatest: (far) => onFar(id, far),
      setAway(far) {
        setAway(far);
        onAway(id, far);
      },
      arrived: () => onArrived(id),
      setTop,
    };
  }

  function older(ahead = OLDER.ahead) {
    loadOlder(
      currentTrack(),
      {
        ...port(),
        setTop: (id) => startTransition(() => setTop(id)),
      },
      items,
      from,
      { ...OLDER, ahead },
    );
  }

  useImperativeHandle(still, () => ({
    older() {
      if (shownItems.length < SHOWN_FIRST) {
        older(Number.POSITIVE_INFINITY);
      } else if (mayLoadOlder(currentTrack())) {
        older();
      }
    },
  }));

  useImperativeHandle(handle, () => ({
    toLatest: () => jumpToLatest(currentTrack(), port()),
    toItem: (item) =>
      jumpToItem(currentTrack(), port(), items, shownItems, from, item),
    toQuoted: (quote) =>
      jumpToQuoted(
        currentTrack(),
        port(),
        lines,
        items,
        shownItems,
        from,
        quote,
        (line) => chat.seek(line),
      ),
  }));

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
    );
  }

  function resized(event: LayoutChangeEvent) {
    stayPut(list.current, () => still.current?.older());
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

  return (
    <View
      testID={TALK_IDS[place]}
      style={[
        styles.talk,
        place === "arriving" ? styles.arriving : null,
        place === "kept" ? HIDDEN : null,
      ]}
      pointerEvents={place === "shown" ? "box-none" : "none"}
      accessibilityElementsHidden={place !== "shown"}
      importantForAccessibility={
        place === "shown" ? "auto" : "no-hide-descendants"
      }
    >
      <ChatFeed
        ref={list}
        shownItems={shownItems}
        lastId={lastOwn(items)?.id}
        onSeen={(seen) => onSeen(id, seen)}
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
        onStartReached={KEEPS_PLACE ? () => older() : undefined}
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
        onRefresh={() => void connection.refresh()}
        onQuote={onQuote}
        onHold={onHold}
      />
    </View>
  );
}

type Drawn = readonly [Talk, Place];

function joined(others: readonly Drawn[], one: Drawn): readonly Drawn[] {
  const at = Number(one[0].id);
  return [
    ...others.filter(([other]) => Number(other.id) < at),
    one,
    ...others.filter(([other]) => Number(other.id) > at),
  ];
}

export function Talks({
  ref,
  talk,
  leaving,
  kept,
  thinking,
  sought,
  over,
  under,
  pulling,
  pictures,
  rooms,
  styles,
  scheme,
  onArrived,
  onFar,
  onAway,
  onSeen,
  onHold,
  onQuote,
}: Omit<Shown, "place" | "handle"> & {
  readonly ref: Ref<TalkHandle>;
  readonly leaving: Talk | null;
  readonly kept: readonly Talk[];
}) {
  const begun = useDeferredValue(talk.id) === talk.id;
  const drawn: readonly Drawn[] = [
    ...kept.map((one) => [one, "kept"] as const),
    ...(leaving === null ? [] : [[leaving, "shown"] as const]),
    ...(leaving === null
      ? [[talk, "shown"] as const]
      : begun
        ? [[talk, "arriving"] as const]
        : []),
  ];
  return drawn
    .reduce(joined, [])
    .map(([one, place]) => (
      <TalkView
        key={one.id}
        handle={one === talk ? ref : null}
        talk={one}
        place={place}
        thinking={one === talk ? thinking : one.working}
        sought={one === talk ? sought : null}
        over={over}
        under={under}
        pulling={pulling}
        pictures={pictures}
        rooms={rooms}
        styles={styles}
        scheme={scheme}
        onArrived={onArrived}
        onFar={onFar}
        onAway={onAway}
        onSeen={onSeen}
        onHold={onHold}
        onQuote={onQuote}
      />
    ));
}
