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

function Run({ opened }: { readonly opened: Opened }) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const end = useListEnd();
  const head = useHeadRoom();
  const { rooms } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const rows = useRef<FlatList<PastLine>>(null);
  const brought = useRef(false);
  const kept = useRef({ first: "", height: 0, offset: 0, room: 0 });
  const sought = soughtLine(opened);
  const at = opened.lines.findIndex((said) => said.line.id === sought);
  const days = daysOf(
    opened.lines.map((said) => said.line),
    new Date(),
  );

  function bring() {
    if (at < 0 || brought.current) {
      return;
    }
    brought.current = true;
    rows.current?.scrollToIndex({
      index: at,
      viewPosition: SOUGHT_AT,
      animated: false,
    });
  }

  function fill() {
    const { height, room } = kept.current;
    if (brought.current && room > 0 && height <= room) {
      find.older();
      find.newer();
    }
  }

  function sized(_width: number, height: number) {
    const first = opened.lines[0]?.line.id ?? "";
    const was = kept.current;
    if (!KEEPS_PLACE && brought.current && first !== was.first) {
      rows.current?.scrollToOffset({
        offset: was.offset + height - was.height,
        animated: false,
      });
    }
    kept.current = { ...was, first, height };
    bring();
    fill();
  }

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
      onContentSizeChange={sized}
      onLayout={(event) => {
        kept.current = {
          ...kept.current,
          room: event.nativeEvent.layout.height,
        };
        fill();
      }}
      onScroll={(event) => {
        kept.current = {
          ...kept.current,
          offset: event.nativeEvent.contentOffset.y,
        };
      }}
      scrollEventThrottle={16}
      onScrollToIndexFailed={(failed) => {
        brought.current = false;
        rows.current?.scrollToOffset({
          offset: failed.averageItemLength * failed.index,
          animated: false,
        });
      }}
      onStartReached={() => {
        if (brought.current) {
          find.older();
        }
      }}
      onEndReached={() => {
        if (brought.current) {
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
