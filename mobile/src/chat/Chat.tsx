import { Ionicons } from "@expo/vector-icons";
import { useRef, useState, useSyncExternalStore } from "react";
import {
  FlatList,
  Pressable,
  RefreshControl,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import type { Quote } from "../link/link";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { AskCard } from "./AskCard";
import { ChatHead } from "./ChatHead";
import { FailedCard } from "./FailedCard";
import { FormCard } from "./FormCard";
import { ChatLine } from "./ChatLine";
import { Composer } from "./Composer";
import { LineMenu } from "./LineMenu";
import { Thinking } from "./Thinking";
import { AWAY_FROM_LATEST, FOLLOW_SLACK, ICON, sheets } from "./look";
import { quotedLine } from "./quote";
import { waitsOnOwner, type Item } from "./store";
import { connection } from "../pc";
import { chat } from ".";

export function Chat() {
  const {
    lines,
    items,
    cards,
    replying,
    held,
    working,
    days,
    drafts,
    tooLarge,
    pictures,
  } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const { phase, pulling } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const asking = cards.some(waitsOnOwner);
  const thinking = working && phase === "open" && !asking;
  const scheme = useScheme();
  const styles = sheets[scheme];
  const list = useRef<FlatList<Item>>(null);
  const following = useRef(true);
  const shown = useRef(false);
  const [away, setAway] = useState(false);

  function scrolled(event: NativeSyntheticEvent<NativeScrollEvent>) {
    const { contentOffset, contentSize, layoutMeasurement } = event.nativeEvent;
    const left =
      contentSize.height - layoutMeasurement.height - contentOffset.y;
    following.current = left <= FOLLOW_SLACK;
    setAway(left > AWAY_FROM_LATEST);
  }

  function grew() {
    if (following.current) {
      list.current?.scrollToEnd({ animated: shown.current });
      shown.current = true;
    }
  }

  function resized() {
    if (following.current) {
      list.current?.scrollToEnd({ animated: false });
    }
  }

  function pulled() {
    void connection.refresh();
  }

  function toLatest() {
    following.current = true;
    list.current?.scrollToEnd({ animated: true });
  }

  function toQuoted(quote: Quote) {
    const target = quotedLine(lines, quote);
    const index = items.findIndex((item) => item.id === target?.id);
    if (index >= 0) {
      following.current = false;
      list.current?.scrollToIndex({ index, animated: true, viewPosition: 0.5 });
    }
  }

  return (
    <SafeAreaView testID="screen" style={styles.screen}>
      <KeyboardAvoidingView behavior="padding" style={styles.screen}>
        <ChatHead styles={styles} scheme={scheme} />
        <View style={styles.lineArea}>
          <FlatList
            ref={list}
            style={styles.lineList}
            data={items}
            keyExtractor={(item) => item.id}
            renderItem={({ item }) =>
              item.kind === "line" ? (
                <ChatLine
                  line={item.line}
                  day={days.get(item.line.id) ?? null}
                  pictures={pictures}
                  styles={styles}
                  scheme={scheme}
                  onQuote={toQuoted}
                />
              ) : item.card.kind === "ask" ? (
                <AskCard card={item.card} styles={styles} />
              ) : item.card.kind === "form" ? (
                <FormCard card={item.card} styles={styles} scheme={scheme} />
              ) : (
                <FailedCard
                  card={item.card}
                  last={item.id === items.at(-1)?.id}
                  styles={styles}
                  scheme={scheme}
                />
              )
            }
            onScroll={scrolled}
            onContentSizeChange={grew}
            onLayout={resized}
            scrollEventThrottle={64}
            onScrollToIndexFailed={(failed) =>
              list.current?.scrollToOffset({
                offset: failed.averageItemLength * failed.index,
                animated: true,
              })
            }
            ListFooterComponent={<Thinking shown={thinking} styles={styles} />}
            refreshControl={
              <RefreshControl
                refreshing={pulling}
                onRefresh={pulled}
                tintColor={palettes[scheme].muted}
                colors={[palettes[scheme].muted]}
                progressBackgroundColor={palettes[scheme].surface}
              />
            }
            keyboardDismissMode="interactive"
            keyboardShouldPersistTaps="handled"
            contentContainerStyle={styles.lines}
          />
          {away ? (
            <Pressable
              testID="to-latest"
              accessibilityRole="button"
              accessibilityLabel={words.toLatest}
              onPress={toLatest}
              style={styles.toLatest}
            >
              <Ionicons
                name="chevron-down"
                size={ICON}
                color={palettes[scheme].text}
              />
            </Pressable>
          ) : null}
        </View>
        <Composer
          replying={replying}
          drafts={drafts}
          tooLarge={tooLarge}
          ready={phase === "open"}
          styles={styles}
          scheme={scheme}
        />
      </KeyboardAvoidingView>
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
