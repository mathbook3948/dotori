import { Ionicons } from "@expo/vector-icons";
import {
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject,
} from "react";
import { useRouter, type Href } from "expo-router";
import {
  FlatList,
  Keyboard,
  Pressable,
  Text,
  TextInput,
  View,
} from "react-native";
import { GestureDetector, usePanGesture } from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { tick } from "../feel";
import { FIND } from "../find/where";
import { glance } from "../glance";
import type { Glance, Glimpse, TopicInfo } from "../link/link";
import { memory } from "../memory";
import { FACT, MEMORY } from "../memory/where";
import { persona } from "../persona";
import { ROUTINES } from "../routines/where";
import { skills } from "../skills";
import { SKILL, SKILLS } from "../skills/where";
import { menu } from "../menu";
import { Confirm } from "../page/Confirm";
import { VeilBy, type Shown } from "../page/Veil";
import { motion, palettes, placed, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { ICON, ICON_SMALL, type Sheet } from "./look";
import { STAY_STILL } from "./pull";
import { START_SLIDE, landsOpen, slidTo } from "./slide";
import { Glass } from "./Glass";
import { MAX_TOPIC_NAME } from "./store";
import { chat } from ".";

type Glyph = keyof typeof Ionicons.glyphMap;

type Place = {
  readonly id: string;
  readonly icon: Glyph;
  readonly name: "routines" | "memory" | "skills";
  readonly to: string;
  readonly listed: keyof Glance;
  readonly opened: (id: string) => Href;
};

const PLACES: readonly Place[] = [
  {
    id: "routines",
    icon: "alarm-outline",
    name: "routines",
    to: ROUTINES,
    listed: "coming",
    opened: (id) => ({ pathname: ROUTINES, params: { id } }),
  },
  {
    id: "memory",
    icon: "document-text-outline",
    name: "memory",
    to: MEMORY,
    listed: "learned",
    opened(id) {
      memory.open(id);
      return { pathname: FACT, params: { id } };
    },
  },
  {
    id: "skills",
    icon: "book-outline",
    name: "skills",
    to: SKILLS,
    listed: "changed",
    opened(name) {
      skills.open(name);
      return SKILL;
    },
  },
];

const SLIDE = {
  duration: Number.parseInt(motion.greet.duration, 10),
  easing: Easing.out(Easing.cubic),
};

export type Siding = {
  readonly open: boolean;
  readonly shown: Shown;
  readonly wide: number;
  readonly show: () => void;
  readonly shut: () => void;
  readonly dragged: (moved: number) => void;
  readonly dropped: (
    moved: number,
    velocity: number,
    canceled: boolean,
  ) => void;
};

export function useSiding(wide: number): Siding {
  const open = useSyncExternalStore(menu.subscribe, menu.snapshot);
  const shown = useSharedValue(menu.snapshot() ? 1 : 0);

  function slideShut() {
    Keyboard.dismiss();
    shown.set(withTiming(0, SLIDE));
  }

  function show() {
    Keyboard.dismiss();
    shown.set(withTiming(1, SLIDE));
    glance.look();
    menu.open(slideShut);
  }

  function shut() {
    slideShut();
    menu.close();
  }

  return {
    open,
    shown,
    wide,
    show,
    shut,
    dragged(moved) {
      shown.set(slidTo(open, moved, wide));
    },
    dropped(moved, velocity, canceled) {
      const lands = canceled ? open : landsOpen(open, moved, velocity, wide);
      if (lands !== open) {
        tick();
      }
      if (lands) {
        show();
      } else {
        shut();
      }
    },
  };
}

export function Places({
  styles,
  scheme,
  siding,
  behind,
  connected,
  topic,
  topics,
  defaultUnread,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly siding: Siding;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly connected: boolean;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const glanced = useSyncExternalStore(glance.subscribe, glance.snapshot);
  const { open, shown, wide, shut, dragged, dropped } = siding;
  const [removing, setRemoving] = useState<TopicInfo | null>(null);

  const pan = usePanGesture({
    runOnJS: true,
    enabled: open,
    activeOffsetX: -START_SLIDE,
    failOffsetX: START_SLIDE,
    failOffsetY: [-STAY_STILL, STAY_STILL],
    onUpdate(event) {
      dragged(event.translationX);
    },
    onDeactivate(event) {
      dropped(event.translationX, event.velocityX, event.canceled);
    },
  });

  const slid = useAnimatedStyle(() => ({
    transform: [{ translateX: (shown.get() - 1) * wide }],
  }));

  function going(to: () => Href) {
    return () => {
      tick();
      shut();
      router.navigate(to());
    };
  }

  function selectTopic(target: string | null) {
    if (target !== topic && !connected) {
      return;
    }
    tick();
    chat.openTopic(target);
    shut();
  }

  function confirmRemove() {
    if (removing === null || !connected) {
      return;
    }
    chat.removeTopic(removing.id);
    shut();
  }

  const confirmTarget = open && connected ? removing : null;

  return (
    <>
      <GestureDetector gesture={pan}>
        <View
          testID="places-layer"
          style={styles.overlay}
          pointerEvents={open ? "auto" : "none"}
          accessibilityElementsHidden={!open}
          importantForAccessibility={open ? "auto" : "no-hide-descendants"}
        >
          <VeilBy
            testID="places-away"
            label={words.closeMenu}
            shown={shown}
            behind={behind}
            onPress={shut}
          />
          <Animated.View
            testID={open ? "places" : "places-shut"}
            style={[styles.placesSpot, placed({ width: wide }), slid]}
          >
            <Glass styles={styles} scheme={scheme} shape="places">
              <SafeAreaView
                edges={["top", "bottom", "left"]}
                style={styles.placesBody}
              >
                <View style={styles.placesHead}>
                  <Text style={styles.placesName}>{look.name}</Text>
                  <Pressable
                    testID="place-find"
                    accessibilityRole="button"
                    accessibilityLabel={words.findMessages}
                    onPress={going(() => FIND)}
                    style={styles.iconButton}
                  >
                    <Ionicons name="search" size={ICON} color={palette.text} />
                  </Pressable>
                </View>
                <FlatList
                  testID="places-list"
                  data={PLACES}
                  keyExtractor={(place) => place.id}
                  keyboardShouldPersistTaps="handled"
                  showsVerticalScrollIndicator={false}
                  contentContainerStyle={styles.placesList}
                  ListHeaderComponent={
                    <TopicsSection
                      open={open}
                      connected={connected}
                      defaultTitle={look.name}
                      topic={topic}
                      topics={topics}
                      defaultUnread={defaultUnread}
                      onClose={shut}
                      onSelect={selectTopic}
                      onRemove={setRemoving}
                      styles={styles}
                      scheme={scheme}
                    />
                  }
                  renderItem={({ item }) => (
                    <Part
                      place={item}
                      rows={glanced[item.listed]}
                      going={going}
                      styles={styles}
                      scheme={scheme}
                    />
                  )}
                />
                <View style={styles.placesFoot}>
                  <Pressable
                    testID="place-settings"
                    accessibilityRole="button"
                    onPress={going(() => SETTINGS)}
                    style={styles.placeRow}
                  >
                    <Ionicons
                      name="settings-outline"
                      size={ICON}
                      color={palette.text}
                    />
                    <Text style={styles.placeText}>{words.settings}</Text>
                  </Pressable>
                </View>
              </SafeAreaView>
            </Glass>
          </Animated.View>
        </View>
      </GestureDetector>
      {confirmTarget === null ? null : (
        <Confirm
          testID="topic-remove"
          ask={{
            title: `${confirmTarget.name}: ${words.asks.removeTopic.title}`,
            yes: words.asks.removeTopic.yes,
          }}
          onYes={confirmRemove}
          onClose={() => setRemoving(null)}
        />
      )}
    </>
  );
}

function TopicsSection({
  open,
  connected,
  defaultTitle,
  topic,
  topics,
  defaultUnread,
  onClose,
  onSelect,
  onRemove,
  styles,
  scheme,
}: {
  readonly open: boolean;
  readonly connected: boolean;
  readonly defaultTitle: string;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly onClose: () => void;
  readonly onSelect: (target: string | null) => void;
  readonly onRemove: (target: TopicInfo) => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const [wasOpen, setWasOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  if (wasOpen !== open) {
    setWasOpen(open);
    if (!open) {
      setAdding(false);
      setDraft("");
    }
  }
  const showAdding = open && adding;

  function toggleAdd() {
    if (!connected) {
      return;
    }
    setAdding((was) => {
      if (was) {
        setDraft("");
      }
      return !was;
    });
  }

  function submitTopic() {
    if (connected && chat.addTopic(draft)) {
      tick();
      setAdding(false);
      setDraft("");
      onClose();
    }
  }

  return (
    <View testID="place-topics">
      <View style={styles.topicHead}>
        <Ionicons name="chatbubble-outline" size={ICON} color={palette.text} />
        <Text style={styles.topicHeadText}>{words.topics}</Text>
        <Pressable
          testID="topic-add"
          accessibilityRole="button"
          accessibilityLabel={words.newTopic}
          disabled={!connected}
          onPress={toggleAdd}
          style={styles.topicAddIcon}
        >
          <Ionicons
            name="add"
            size={ICON}
            color={connected ? palette.muted : palette.line}
          />
        </Pressable>
      </View>
      {showAdding ? (
        <TopicAddBox
          connected={connected}
          draft={draft}
          onDraft={setDraft}
          onSubmit={submitTopic}
          styles={styles}
          scheme={scheme}
        />
      ) : null}
      <TopicItem
        testID="topic-default"
        title={defaultTitle}
        preview={null}
        active={topic === null}
        unread={defaultUnread}
        connected={connected}
        styles={styles}
        scheme={scheme}
        onSelect={() => onSelect(null)}
      />
      {topics.map((item) => (
        <TopicItem
          key={item.id}
          testID={`topic-row-${item.id}`}
          removeTestID={`topic-remove-${item.id}`}
          title={item.name}
          preview={item.preview}
          active={topic === item.id}
          unread={item.unread}
          connected={connected}
          styles={styles}
          scheme={scheme}
          onSelect={() => onSelect(item.id)}
          onRemove={() => {
            tick();
            onRemove(item);
          }}
        />
      ))}
      <View style={styles.topicDivider} />
    </View>
  );
}

function TopicAddBox({
  connected,
  draft,
  onDraft,
  onSubmit,
  styles,
  scheme,
}: {
  readonly connected: boolean;
  readonly draft: string;
  readonly onDraft: (value: string) => void;
  readonly onSubmit: () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const trimmed = draft.trim();
  const ready =
    connected && trimmed !== "" && Array.from(trimmed).length <= MAX_TOPIC_NAME;
  return (
    <View style={styles.topicAddBox}>
      <TextInput
        testID="topic-add-input"
        value={draft}
        onChangeText={onDraft}
        placeholder={words.newTopicName}
        placeholderTextColor={palette.muted}
        maxLength={MAX_TOPIC_NAME}
        autoFocus
        returnKeyType="done"
        onSubmitEditing={onSubmit}
        style={styles.topicAddInput}
      />
      <Pressable
        testID="topic-add-submit"
        accessibilityRole="button"
        accessibilityLabel={words.createTopic}
        disabled={!ready}
        onPress={onSubmit}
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

function TopicItem({
  testID,
  removeTestID,
  title,
  preview,
  active,
  unread,
  connected,
  styles,
  scheme,
  onSelect,
  onRemove,
}: {
  readonly testID: string;
  readonly removeTestID?: string;
  readonly title: string;
  readonly preview: string | null;
  readonly active: boolean;
  readonly unread: boolean;
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSelect: () => void;
  readonly onRemove?: () => void;
}) {
  const palette = palettes[scheme];
  const showUnread = !active && unread;
  return (
    <View style={active ? styles.topicRowActive : styles.topicRow}>
      <Pressable
        testID={testID}
        accessibilityRole="button"
        accessibilityState={{ selected: active }}
        onPress={onSelect}
        style={styles.topicRowMain}
      >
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
            color={palette.primary}
          />
        ) : showUnread ? (
          <View style={styles.topicRowDot} />
        ) : null}
      </Pressable>
      {onRemove === undefined ? null : (
        <Pressable
          testID={removeTestID}
          accessibilityRole="button"
          accessibilityLabel={words.removeTopic}
          disabled={!connected}
          onPress={onRemove}
          style={styles.topicRemoveButton}
        >
          <Ionicons
            name="trash-outline"
            size={ICON_SMALL}
            color={connected ? palette.muted : palette.line}
          />
        </Pressable>
      )}
    </View>
  );
}

function Part({
  place,
  rows,
  going,
  styles,
  scheme,
}: {
  readonly place: Place;
  readonly rows: readonly Glimpse[];
  readonly going: (to: () => Href) => () => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View>
      <Pressable
        testID={`place-${place.id}`}
        accessibilityRole="button"
        onPress={going(() => place.to)}
        style={styles.placeRow}
      >
        <Ionicons name={place.icon} size={ICON} color={palettes[scheme].text} />
        <Text style={styles.placeText}>{words[place.name]}</Text>
      </Pressable>
      {rows.map((row) => (
        <Pressable
          key={row.id}
          testID={`glimpse-${place.id}`}
          accessibilityRole="button"
          accessibilityLabel={
            row.under === null ? row.title : `${row.title}, ${row.under}`
          }
          onPress={going(() => place.opened(row.id))}
          style={styles.glimpse}
        >
          <Text numberOfLines={1} style={styles.glimpseTitle}>
            {row.title}
          </Text>
          {row.under === null ? null : (
            <Text numberOfLines={1} style={styles.glimpseUnder}>
              {row.under}
            </Text>
          )}
        </Pressable>
      ))}
    </View>
  );
}
