import { Ionicons } from "@expo/vector-icons";
import {
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject,
} from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { Character } from "../character/Character";
import type { TopicInfo } from "../link/link";
import { Away, Veil } from "../page/Veil";
import { persona } from "../persona";
import { palettes, placed, spacing, type Scheme } from "../theme";
import { words } from "../words";
import { Glass } from "./Glass";
import { ICON, ICON_SMALL, topicFigure, type Sheet } from "./look";
import { moving } from "./motion";
import { chat } from ".";

function TopicRow({
  testID,
  isDefault,
  title,
  preview,
  active,
  unread,
  styles,
  scheme,
  onSelect,
}: {
  readonly testID: string;
  readonly isDefault: boolean;
  readonly title: string;
  readonly preview: string | null;
  readonly active: boolean;
  readonly unread: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSelect: () => void;
}) {
  return (
    <Pressable
      testID={testID}
      accessibilityRole="menuitem"
      onPress={onSelect}
      style={active ? styles.topicRowActive : styles.topicRow}
    >
      <View style={styles.topicIconBox}>
        {isDefault ? (
          <Character
            side={ICON}
            ground={palettes[scheme].surface}
            scheme={scheme}
            moving={topicFigure}
          />
        ) : (
          <Ionicons
            name="chatbubble-outline"
            size={ICON_SMALL}
            color={palettes[scheme].muted}
          />
        )}
      </View>
      <View style={styles.topicRowWords}>
        <Text style={styles.topicRowText} numberOfLines={1}>
          {title}
        </Text>
        {preview !== null && preview !== "" ? (
          <Text style={styles.topicPreview} numberOfLines={1}>
            {preview}
          </Text>
        ) : null}
      </View>
      {active ? (
        <Ionicons
          name="checkmark"
          size={ICON_SMALL}
          color={palettes[scheme].primary}
        />
      ) : unread ? (
        <View style={styles.topicRowDot} />
      ) : null}
    </Pressable>
  );
}

function TopicAdd({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const ready = draft.trim() !== "";

  function submit() {
    if (chat.addTopic(draft)) {
      setDraft("");
      setAdding(false);
    }
  }

  if (!adding) {
    return (
      <Pressable
        testID="topic-add"
        accessibilityRole="button"
        accessibilityLabel={words.newTopic}
        onPress={() => setAdding(true)}
        style={styles.topicAddRow}
      >
        <Ionicons name="add" size={ICON} color={palettes[scheme].muted} />
        <Text style={styles.topicAddText}>{words.newTopic}</Text>
      </Pressable>
    );
  }

  return (
    <View style={styles.topicAddBox}>
      <TextInput
        testID="topic-add-input"
        value={draft}
        onChangeText={setDraft}
        placeholder={words.newTopicName}
        placeholderTextColor={palettes[scheme].muted}
        autoFocus
        returnKeyType="done"
        onSubmitEditing={submit}
        style={styles.topicAddInput}
      />
      <Pressable
        testID="topic-add-submit"
        accessibilityRole="button"
        accessibilityLabel={words.createTopic}
        disabled={!ready}
        onPress={submit}
        style={ready ? styles.topicAddButton : styles.topicAddButtonOff}
      >
        <Text
          style={
            ready ? styles.topicAddButtonText : styles.topicAddButtonOffText
          }
        >
          {words.createTopic}
        </Text>
      </Pressable>
    </View>
  );
}

export function TopicMenu({
  topic,
  topics,
  defaultUnread,
  over,
  styles,
  scheme,
  behind,
}: {
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly over: number;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  return (
    <View testID="topic-menu-overlay" style={styles.overlay}>
      <Veil behind={behind} />
      <Away
        testID="topic-scrim"
        label={words.closeMenu}
        onPress={chat.closeTopicMenu}
      />
      <Animated.View
        testID="topic-menu"
        style={[
          styles.topicMenuPlace,
          moving.menu,
          placed({ top: over + spacing.xs }),
        ]}
      >
        <Glass styles={styles} scheme={scheme} shape="topicMenu">
          <FlatList
            style={styles.topicList}
            data={topics}
            keyExtractor={(item) => item.id}
            keyboardShouldPersistTaps="handled"
            ListHeaderComponent={
              <TopicRow
                testID="topic-default"
                isDefault
                title={look.name}
                preview={null}
                active={topic === null}
                unread={defaultUnread}
                styles={styles}
                scheme={scheme}
                onSelect={() => chat.openTopic(null)}
              />
            }
            renderItem={({ item }) => (
              <TopicRow
                testID={`topic-row-${item.id}`}
                isDefault={false}
                title={item.name}
                preview={item.preview}
                active={topic === item.id}
                unread={item.unread}
                styles={styles}
                scheme={scheme}
                onSelect={() => chat.openTopic(item.id)}
              />
            )}
          />
          <View style={styles.topicDivider} />
          <TopicAdd styles={styles} scheme={scheme} />
        </Glass>
      </Animated.View>
    </View>
  );
}
