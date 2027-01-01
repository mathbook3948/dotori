import { useRef, useSyncExternalStore } from "react";
import { FlatList, ScrollView, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { MemoryList, MemoryPart } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { NavItem } from "../page/NavItem";
import { Pane, PaneHead, PaneMain, PaneSearch, PaneTop } from "../page/Pane";
import { Failed } from "../page/Wrong";
import { words } from "../words";
import { FactPlace } from "./FactPlace";
import { Heading } from "./Heading";
import { partIcon } from "./icons";
import { itemsOf, RECENT, type Item } from "./listed";
import { usePlace, type Place } from "./place";
import { nothingKept, withParts } from "./store";
import { memory } from ".";

const FIRST_FACTS = 24;
const SOUGHT_AT = 0.3;

export function MemoryPane({
  initialPart = null,
  initialFact = null,
}: {
  readonly initialPart?: string | null;
  readonly initialFact?: string | null;
}) {
  const kept = useSyncExternalStore(memory.subscribe, memory.snapshot);
  const { query } = kept;
  const list = withParts(kept);
  const styles = useSheet();
  const place = usePlace(list, initialPart, initialFact);
  const holds = list !== null && !nothingKept(list);

  return (
    <Pane testID="memory">
      {holds ? (
        <Parts
          parts={list.parts}
          shown={query === "" ? place.id : null}
          onTurn={place.turn}
        />
      ) : null}
      <PaneMain>
        <PaneHead>
          <PaneTop title={words.memory}>
            {holds ? (
              <PaneSearch
                testID="memory-search"
                value={query}
                placeholder={words.searchMemory}
                place="beside"
                onChange={memory.search}
              />
            ) : null}
          </PaneTop>
          <View style={styles.paneHeadBare} />
        </PaneHead>
        <Arrived
          value={list}
          render={(arrived) => (
            <Listed key={place.id} list={arrived} place={place} />
          )}
        />
      </PaneMain>
    </Pane>
  );
}

function Parts({
  parts,
  shown,
  onTurn,
}: {
  readonly parts: readonly MemoryPart[];
  readonly shown: string | null;
  readonly onTurn: (id: string) => void;
}) {
  const styles = useSheet();
  return (
    <FlatList
      data={parts}
      keyExtractor={(part) => part.id}
      style={styles.paneNav}
      contentContainerStyle={styles.paneNavInside}
      renderItem={({ item }) => (
        <PartRow
          part={item}
          on={item.id === shown}
          onPress={() => onTurn(item.id)}
        />
      )}
    />
  );
}

function PartRow({
  part,
  on,
  onPress,
}: {
  readonly part: MemoryPart;
  readonly on: boolean;
  readonly onPress: () => void;
}) {
  const styles = useSheet();
  return (
    <View style={part.id === RECENT ? styles.paneNavFirst : null}>
      <NavItem
        testID={`memory-part-${part.id}`}
        icon={partIcon(part.id)}
        label={part.name}
        count={part.count}
        on={on}
        onPress={onPress}
      />
    </View>
  );
}

function Listed({
  list,
  place,
}: {
  readonly list: MemoryList;
  readonly place: Place;
}) {
  const { open } = place;
  const styles = useSheet();
  const rows = useRef<FlatList<Item>>(null);
  const brought = useRef(open === null);
  const items = itemsOf(list, place.id, place.aside);
  const at = items.findIndex(({ id }) => id === open);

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

  if (nothingKept(list)) {
    return (
      <ScrollView contentContainerStyle={styles.paneInside}>
        <EmptyPart
          testID="memory-empty"
          icon="document-text-outline"
          title={list.empty.title}
          hint={list.empty.hint}
        >
          <Failed testID="memory-failed" failed={list.failed} />
        </EmptyPart>
      </ScrollView>
    );
  }
  return (
    <FlatList
      ref={rows}
      data={items}
      keyExtractor={(item) => item.id}
      initialNumToRender={Math.max(FIRST_FACTS, at + 1)}
      onContentSizeChange={bring}
      onScrollToIndexFailed={(failed) => {
        rows.current?.scrollToOffset({
          offset: failed.averageItemLength * failed.index,
          animated: false,
        });
      }}
      keyboardShouldPersistTaps="handled"
      style={styles.paneBody}
      contentContainerStyle={styles.paneInside}
      ListEmptyComponent={
        <Text testID="memory-missed" style={styles.paneSaid}>
          {list.empty.title}
        </Text>
      }
      ListFooterComponent={
        <Failed testID="memory-failed" failed={list.failed} />
      }
      renderItem={({ item }) =>
        item.kind === "head" ? (
          <Heading section={item.section} first={item.first} />
        ) : (
          <FactPlace
            row={item.row}
            open={item.id === open}
            onChoose={() => place.choose(item.id)}
            onFollow={place.follow}
          />
        )
      }
    />
  );
}
