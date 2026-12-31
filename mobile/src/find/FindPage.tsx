import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import {
  SafeAreaView,
  useSafeAreaInsets,
} from "react-native-safe-area-context";
import { Glass } from "../chat/Glass";
import { GlassButton } from "../chat/GlassButton";
import { ICON, sheets, type Sheet } from "../chat/look";
import { tick } from "../feel";
import type { Hit } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { Frame } from "../page/Frame";
import { EMPTY_ICON } from "../page/look";
import { useWide } from "../room";
import { palettes, useScheme, type Scheme } from "../theme";
import { words } from "../words";
import { marked } from "./marked";
import { arrivedFind, type Looked } from "./store";
import { PAST } from "./where";
import { find } from ".";

const ABOVE_BAR = ["top", "left", "right"] as const;

export function FindPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  const router = useRouter();
  const wide = useWide();
  const insets = useSafeAreaInsets();
  const { looked } = useSyncExternalStore(find.subscribe, find.snapshot);

  function closed() {
    tick();
    router.back();
  }

  return (
    <Frame testID="find" edges={ABOVE_BAR}>
      <KeyboardAvoidingView
        behavior="padding"
        keyboardVerticalOffset={-insets.bottom}
        style={wide ? styles.findWide : styles.screen}
      >
        <View style={styles.findBody}>
          <Found looked={looked} styles={styles} scheme={scheme} />
        </View>
        <SafeAreaView edges={["bottom"]} style={styles.findBar}>
          <View style={styles.findField}>
            <Glass styles={styles} scheme={scheme} shape="findGlass">
              <View style={styles.findInside}>
                <Ionicons name="search" size={ICON} color={palette.muted} />
                <TextInput
                  testID="find-input"
                  autoFocus
                  value={looked.query}
                  onChangeText={find.search}
                  placeholder={words.findMessages}
                  placeholderTextColor={palette.muted}
                  accessibilityLabel={words.findMessages}
                  returnKeyType="search"
                  autoCorrect={false}
                  style={styles.input}
                />
              </View>
            </Glass>
          </View>
          <GlassButton
            testID="find-close"
            label={words.close}
            icon="close"
            scheme={scheme}
            onPress={closed}
          />
        </SafeAreaView>
      </KeyboardAvoidingView>
    </Frame>
  );
}

function Found({
  looked,
  styles,
  scheme,
}: {
  readonly looked: Looked;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (looked.query.trim() === "") {
    return (
      <View testID="find-blank" style={styles.findBlank}>
        <Ionicons
          name="search"
          size={EMPTY_ICON}
          color={palettes[scheme].muted}
        />
      </View>
    );
  }
  return (
    <Arrived
      value={arrivedFind(looked)}
      render={(arrived) =>
        arrived.failed !== null ? (
          <EmptyPart
            testID="find-failed"
            icon="search"
            title={arrived.failed}
            hint=""
          />
        ) : arrived.hits.length === 0 ? (
          <EmptyPart
            testID="find-none"
            icon="search"
            title={arrived.none}
            hint=""
          />
        ) : (
          <Hits looked={arrived} styles={styles} />
        )
      }
    />
  );
}

function Hits({
  looked,
  styles,
}: {
  readonly looked: Looked;
  readonly styles: Sheet;
}) {
  return (
    <FlatList
      testID="find-hits"
      data={looked.hits}
      keyExtractor={(hit) => hit.id}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      onEndReached={find.more}
      contentContainerStyle={styles.findHits}
      renderItem={({ item }) => <Row hit={item} styles={styles} />}
    />
  );
}

function Row({ hit, styles }: { readonly hit: Hit; readonly styles: Sheet }) {
  const router = useRouter();
  const topic =
    hit.topic === undefined || hit.topic === null || hit.topic === ""
      ? null
      : hit.topic;
  const speaker = topic === null ? hit.who : `${hit.who}, ${topic}`;

  function opened() {
    tick();
    find.open(hit);
    router.navigate(PAST);
  }

  return (
    <Pressable
      testID="find-hit"
      accessibilityRole="button"
      accessibilityLabel={
        hit.day === null
          ? `${speaker}, ${hit.text}`
          : `${speaker}, ${hit.day}, ${hit.text}`
      }
      onPress={opened}
      style={styles.findHit}
    >
      <View style={styles.findHitHead}>
        <Text numberOfLines={1} style={styles.findHitWho}>
          {hit.who}
        </Text>
        {topic === null ? null : (
          <Text numberOfLines={1} style={styles.findHitTopic}>
            {topic}
          </Text>
        )}
        {hit.day === null ? null : (
          <Text style={styles.findHitDay}>{hit.day}</Text>
        )}
      </View>
      <Text numberOfLines={2} style={styles.findHitText}>
        {marked(hit.text, hit.marks).map((part) =>
          part.marked ? (
            <Text key={part.id} testID="find-mark" style={styles.findMark}>
              {part.text}
            </Text>
          ) : (
            part.text
          ),
        )}
      </Text>
    </Pressable>
  );
}
