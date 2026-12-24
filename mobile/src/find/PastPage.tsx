import { useRef, useSyncExternalStore } from "react";
import { FlatList } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { ChatLine } from "../chat/ChatLine";
import { dayName, daysOf } from "../chat/days";
import { KEEPS_PLACE, sheets } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { chat } from "../chat";
import type { PastLine } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyCard } from "../page/Empty";
import { useHeadRoom, useListEnd } from "../page/end";
import { placed, useScheme } from "../theme";
import { arrivedPast, soughtLine, type Opened } from "./store";
import { find } from ".";

const NO_PICTURES: ReadonlyMap<string, string> = new Map();
const SOUGHT_AT = 0.3;

export function PastPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { opened } = useSyncExternalStore(find.subscribe, find.snapshot);
  const sought = opened === null ? null : soughtLine(opened);
  const found = opened?.lines.find((said) => said.line.id === sought) ?? null;

  return (
    <SafeAreaView testID="past" edges={["top"]} style={styles.screen}>
      <PageHead
        title={
          found === null || found.line.at <= 0
            ? ""
            : dayName(new Date(found.line.at), new Date())
        }
      />
      <Arrived
        value={arrivedPast(opened)}
        render={(arrived) =>
          arrived.failed !== null ? (
            <EmptyCard testID="past-failed" said={arrived.failed} />
          ) : (
            <Run opened={arrived} />
          )
        }
      />
    </SafeAreaView>
  );
}

type RunTrack = {
  brought: boolean;
  first: string;
  height: number;
  offset: number;
  room: number;
};

function bringSought(
  track: RunTrack,
  at: number,
  rows: FlatList<PastLine> | null,
) {
  if (at < 0 || track.brought) {
    return;
  }
  track.brought = true;
  rows?.scrollToIndex({
    index: at,
    viewPosition: SOUGHT_AT,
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
) {
  if (!KEEPS_PLACE && track.brought && first !== track.first) {
    rows?.scrollToOffset({
      offset: track.offset + height - track.height,
      animated: false,
    });
  }
  track.first = first;
  track.height = height;
  bringSought(track, at, rows);
  fillShort(track);
}

function Run({ opened }: { readonly opened: Opened }) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const end = useListEnd();
  const head = useHeadRoom();
  const { rooms } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const rows = useRef<FlatList<PastLine>>(null);
  const track = useRef<RunTrack>({
    brought: false,
    first: "",
    height: 0,
    offset: 0,
    room: 0,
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
      style={[styles.pastRun, placed({ marginTop: head.lift })]}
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
        )
      }
      onLayout={(event) => {
        track.current.room = event.nativeEvent.layout.height;
        fillShort(track.current);
      }}
      onScroll={(event) => {
        track.current.offset = event.nativeEvent.contentOffset.y;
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
        styles.lines,
        placed({ paddingTop: head.room, paddingBottom: end }),
      ]}
      renderItem={({ item }) => (
        <ChatLine
          line={item.line}
          day={days.get(item.line.id) ?? null}
          pictures={NO_PICTURES}
          rooms={rooms}
          flash={
            item.line.id === sought
              ? { id: sought, line: sought, times: 1 }
              : null
          }
          styles={styles}
          scheme={scheme}
          still
        />
      )}
    />
  );
}
