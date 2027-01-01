import { useRef, type ReactElement } from "react";
import { FlatList } from "react-native";
import { daysOf } from "../chat/days";
import { KEEPS_PLACE, type Sheet } from "../chat/look";
import type { PastLine } from "../link/link";
import { placed } from "../theme";
import { soughtLine, type Opened } from "./store";
import { find } from ".";

type RunTrack = {
  brought: boolean;
  first: string;
  height: number;
  offset: number;
  room: number;
  home: number | null;
  roamed: boolean;
};

export type Sight = { readonly at: number; readonly under: number };

function bringSought(
  track: RunTrack,
  at: number,
  rows: FlatList<PastLine> | null,
  sight: Sight,
) {
  if (at < 0 || track.brought) {
    return;
  }
  track.brought = true;
  rows?.scrollToIndex({
    index: at,
    viewPosition: sight.at,
    viewOffset: sight.under,
    animated: false,
  });
}

function fillShort(track: RunTrack) {
  if (track.brought && track.room > 0 && track.height <= track.room) {
    find.older();
    find.newer();
  }
}

function resizeRun(
  track: RunTrack,
  first: string,
  height: number,
  at: number,
  rows: FlatList<PastLine> | null,
  sight: Sight,
) {
  if (!KEEPS_PLACE && track.brought && first !== track.first) {
    rows?.scrollToOffset({
      offset: track.offset + height - track.height,
      animated: false,
    });
  }
  track.first = first;
  track.height = height;
  bringSought(track, at, rows, sight);
  fillShort(track);
}

function reachedEnd(track: RunTrack, offset: number): boolean {
  const down = offset > track.offset;
  track.offset = offset;
  if (!track.brought) {
    return false;
  }
  track.home ??= offset;
  track.roamed ||= offset !== track.home;
  return track.roamed && down && offset + track.room >= track.height - 1;
}

export function Run({
  opened,
  sight,
  look,
  lift = 0,
  over,
  under,
  styles,
  onEnd,
  line,
}: {
  readonly opened: Opened;
  readonly sight: Sight;
  readonly look: "lines" | "linesWide";
  readonly lift?: number;
  readonly over: number;
  readonly under: number;
  readonly styles: Sheet;
  readonly onEnd?: () => void;
  readonly line: (
    said: PastLine,
    day: string | null,
    sought: boolean,
  ) => ReactElement;
}) {
  const rows = useRef<FlatList<PastLine>>(null);
  const track = useRef<RunTrack>({
    brought: false,
    first: "",
    height: 0,
    offset: 0,
    room: 0,
    home: null,
    roamed: false,
  });
  const sought = soughtLine(opened);
  const at = opened.lines.findIndex((said) => said.line.id === sought);
  const days = daysOf(
    opened.lines.map((said) => said.line),
    new Date(),
  );

  return (
    <FlatList
      ref={rows}
      testID="past-lines"
      style={[styles.pastRun, placed({ marginTop: lift })]}
      data={opened.lines}
      keyExtractor={(said) => said.line.id}
      initialNumToRender={Math.max(opened.lines.length, 1)}
      maintainVisibleContentPosition={
        KEEPS_PLACE ? { minIndexForVisible: 0 } : undefined
      }
      onContentSizeChange={(_width, height) =>
        resizeRun(
          track.current,
          opened.lines[0]?.line.id ?? "",
          height,
          at,
          rows.current,
          sight,
        )
      }
      onLayout={(event) => {
        track.current.room = event.nativeEvent.layout.height;
        fillShort(track.current);
      }}
      onScroll={(event) => {
        const ended = reachedEnd(
          track.current,
          event.nativeEvent.contentOffset.y,
        );
        if (ended && opened.newer === null) {
          onEnd?.();
        }
      }}
      scrollEventThrottle={16}
      onScrollToIndexFailed={(failed) => {
        track.current.brought = false;
        rows.current?.scrollToOffset({
          offset: failed.averageItemLength * failed.index,
          animated: false,
        });
      }}
      onStartReached={() => {
        if (track.current.brought) {
          find.older();
        }
      }}
      onEndReached={() => {
        if (track.current.brought) {
          find.newer();
        }
      }}
      contentContainerStyle={[
        styles[look],
        placed({ paddingTop: over, paddingBottom: under }),
      ]}
      renderItem={({ item }) =>
        line(item, days.get(item.line.id) ?? null, item.line.id === sought)
      }
    />
  );
}
