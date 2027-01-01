import { useIsFocused } from "expo-router";
import { useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import {
  FlatList,
  Pressable,
  Text,
  TextInput,
  View,
  type TextInputKeyPressEvent,
} from "react-native";
import { chat } from "../chat";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import { logoOf } from "../chat/origin";
import type { Hit } from "../link/link";
import { connection } from "../pc";
import { arrival } from "../page/arrival";
import { Icon } from "../page/Icon";
import { PaneButton, useToChat } from "../page/Pane";
import { Away } from "../page/Veil";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { FOUND_EDGE, FOUND_ICON, FOUND_ROW, SEARCH_ICON } from "./findParts";
import { FoundText } from "./Found";
import { arrivedFind, type Finding } from "./store";
import { find } from ".";

const STEPS: Readonly<Record<string, number>> = { ArrowUp: -1, ArrowDown: 1 };

type Room = { offset: number; height: number };

function topicOf(hit: Hit): string | null {
  const { topics } = chat.snapshot();
  return topics.find(({ name }) => name === hit.topic)?.id ?? null;
}

export function FindCard() {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const front = useIsFocused();
  const toChat = useToChat();
  const now = useSyncExternalStore(find.subscribe, find.snapshot);
  const { query, hits, answered } = now.looked;
  const [chosen, setChosen] = useState(0);
  const rows = useRef<FlatList<Hit>>(null);
  const room = useRef<Room>({ offset: 0, height: 0 });

  function closed() {
    if (now.opened?.arrived === false) {
      find.leave();
    }
    toChat();
  }

  function picked(hit: Hit) {
    find.open(hit, () => {
      chat.openTopic(topicOf(hit));
      toChat();
    });
  }

  function typed(text: string) {
    setChosen(0);
    find.search(text);
  }

  function choose(at: number) {
    if (hits[at] === undefined) {
      return;
    }
    setChosen(at);
    const { offset, height } = room.current;
    const top = at * FOUND_ROW;
    const bottom = top + FOUND_ROW + 2 * FOUND_EDGE;
    if (top < offset || bottom > offset + height) {
      rows.current?.scrollToOffset({
        offset: top < offset ? top : bottom - height,
        animated: false,
      });
    }
  }

  function pressed(event: TextInputKeyPressEvent) {
    const step = STEPS[event.nativeEvent.key];
    if (step !== undefined) {
      event.preventDefault();
      choose(chosen + step);
    }
  }

  function entered() {
    const hit = hits[chosen];
    if (answered && hit !== undefined) {
      picked(hit);
    }
  }

  return (
    <View style={front ? styles.findRoom : styles.paneUnder}>
      <Away testID="page-outside" label={words.close} onPress={closed} />
      <View testID="find-card" style={styles.findCard}>
        <View style={styles.findAsk}>
          <Icon
            name="search"
            size={ICON_SMALL}
            wideSize={SEARCH_ICON}
            color={muted}
          />
          <TextInput
            testID="find-input"
            autoFocus
            selectTextOnFocus
            value={query}
            onChangeText={typed}
            onKeyPress={pressed}
            onSubmitEditing={entered}
            submitBehavior="submit"
            placeholder={words.findMessages}
            placeholderTextColor={muted}
            accessibilityLabel={words.findMessages}
            autoCorrect={false}
            style={styles.paneSearchInput}
          />
          <PaneButton
            testID="find-close"
            label={words.close}
            icon="close"
            onPress={closed}
          />
        </View>
        <Results now={now}>
          <FlatList
            ref={rows}
            testID="find-hits"
            data={hits}
            keyExtractor={(hit) => hit.id}
            getItemLayout={(_hits, index) => ({
              length: FOUND_ROW,
              offset: FOUND_EDGE + index * FOUND_ROW,
              index,
            })}
            keyboardShouldPersistTaps="handled"
            onEndReached={find.more}
            onLayout={(event) => {
              room.current.height = event.nativeEvent.layout.height;
            }}
            onScroll={(event) => {
              room.current.offset = event.nativeEvent.contentOffset.y;
            }}
            scrollEventThrottle={16}
            style={styles.findRows}
            contentContainerStyle={styles.findRowsInside}
            renderItem={({ item, index }) => (
              <Row
                hit={item}
                on={index === chosen}
                onOver={() => setChosen(index)}
                onPick={() => picked(item)}
              />
            )}
          />
        </Results>
      </View>
    </View>
  );
}

type Noted = { readonly id: string; readonly said: string };

function noteOf(
  { looked, opened }: Finding,
  phase: Parameters<typeof arrival>[1],
): Noted | null {
  const failed = opened?.failed ?? looked.failed;
  if (failed !== null) {
    return { id: "find-failed", said: failed };
  }
  const { kind } = arrival(arrivedFind(looked), phase);
  if (kind === "away") {
    return { id: "page-away", said: words.pcAway };
  }
  return kind === "here" && looked.hits.length === 0
    ? { id: "find-none", said: looked.none }
    : null;
}

function Results({
  now,
  children,
}: {
  readonly now: Finding;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  const { phase } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  if (now.looked.query.trim() === "") {
    return null;
  }
  const note = noteOf(now, phase);
  if (note !== null) {
    return (
      <View testID={note.id} style={styles.findNote}>
        <Text style={styles.findNoteText}>{note.said}</Text>
      </View>
    );
  }
  return now.looked.hits.length === 0 ? null : children;
}

function Row({
  hit,
  on,
  onOver,
  onPick,
}: {
  readonly hit: Hit;
  readonly on: boolean;
  readonly onOver: () => void;
  readonly onPick: () => void;
}) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const glyph = logoOf(hit.channel ?? "");
  const topic = hit.topic ?? "";
  return (
    <Pressable
      testID="find-hit"
      accessibilityRole="button"
      accessibilityLabel={[hit.who, topic, hit.day ?? "", hit.text]
        .filter((part) => part !== "")
        .join(", ")}
      onPointerMove={onOver}
      onPress={onPick}
      style={on ? styles.findRowOn : styles.findRow}
    >
      <View style={styles.findRowHead}>
        {glyph === null ? null : (
          <Icon
            name={glyph}
            size={FOUND_ICON}
            wideSize={FOUND_ICON}
            color={muted}
          />
        )}
        <Text numberOfLines={1} style={styles.findRowWho}>
          {hit.who}
        </Text>
        {topic === "" ? null : (
          <Text numberOfLines={1} style={styles.findRowTopic}>
            {topic}
          </Text>
        )}
        {hit.day === null ? null : (
          <Text style={styles.findRowDay}>{hit.day}</Text>
        )}
      </View>
      <Text numberOfLines={1} style={styles.findNoteText}>
        <FoundText text={hit.text} marks={hit.marks} styles={styles} />
      </Text>
    </Pressable>
  );
}
