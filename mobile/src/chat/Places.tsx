import { Ionicons } from "@expo/vector-icons";
import {
  useId,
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
import { Sheet as ModalSheet, SheetHead } from "../page/Sheet";
import { sheet as sheetStore } from "../page/store";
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
  const [adding, setAdding] = useState(false);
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

  function submitAdd(name: string) {
    if (connected && chat.addTopic(name)) {
      shut();
    }
  }

  function confirmRemove(target: TopicInfo) {
    if (connected) {
      chat.removeTopic(target.id);
      shut();
    }
  }

  const modalsActive = open && connected;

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
                      connected={connected}
                      defaultTitle={look.name}
                      topic={topic}
                      topics={topics}
                      defaultUnread={defaultUnread}
                      onAdd={() => setAdding(connected)}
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
      <TopicModals
        active={modalsActive}
        adding={adding}
        removing={removing}
        styles={styles}
        scheme={scheme}
        onAddSubmit={submitAdd}
        onAddClose={() => setAdding(false)}
        onRemoveConfirm={confirmRemove}
        onRemoveClose={() => setRemoving(null)}
      />
    </>
  );
}

function TopicModals({
  active,
  adding,
  removing,
  styles,
  scheme,
  onAddSubmit,
  onAddClose,
  onRemoveConfirm,
  onRemoveClose,
}: {
  readonly active: boolean;
  readonly adding: boolean;
  readonly removing: TopicInfo | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onAddSubmit: (name: string) => void;
  readonly onAddClose: () => void;
  readonly onRemoveConfirm: (target: TopicInfo) => void;
  readonly onRemoveClose: () => void;
}) {
  if (!active) {
    return null;
  }
  return (
    <>
      {adding ? (
        <AddTopicSheet
          connected={active}
          styles={styles}
          scheme={scheme}
          onSubmit={onAddSubmit}
          onClose={onAddClose}
        />
      ) : null}
      {removing === null ? null : (
        <Confirm
          testID="topic-remove"
          ask={{
            title: `${removing.name}: ${words.asks.removeTopic.title}`,
            yes: words.asks.removeTopic.yes,
          }}
          onYes={() => onRemoveConfirm(removing)}
          onClose={onRemoveClose}
        />
      )}
    </>
  );
}

function TopicsSection({
  connected,
  defaultTitle,
  topic,
  topics,
  defaultUnread,
  onAdd,
  onSelect,
  onRemove,
  styles,
  scheme,
}: {
  readonly connected: boolean;
  readonly defaultTitle: string;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly onAdd: () => void;
  readonly onSelect: (target: string | null) => void;
  readonly onRemove: (target: TopicInfo) => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];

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
          onPress={onAdd}
          style={styles.topicAddIcon}
        >
          <Ionicons
            name="add"
            size={ICON}
            color={connected ? palette.muted : palette.line}
          />
        </Pressable>
      </View>
      <TopicItem
        testID="topic-default"
        title={defaultTitle}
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

function AddTopicSheet({
  connected,
  styles,
  scheme,
  onSubmit,
  onClose,
}: {
  readonly connected: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onSubmit: (name: string) => void;
  readonly onClose: () => void;
}) {
  const palette = palettes[scheme];
  const id = useId();
  const [draft, setDraft] = useState("");
  const trimmed = draft.trim();
  const ready =
    connected && trimmed !== "" && Array.from(trimmed).length <= MAX_TOPIC_NAME;

  function submit() {
    if (!ready) {
      return;
    }
    tick();
    sheetStore.leave(id, () => {
      onClose();
      onSubmit(trimmed);
    });
  }

  return (
    <ModalSheet id={id} testID="topic-add-sheet" onClose={onClose}>
      <SheetHead id={id}>
        <View style={styles.topicModalHead}>
          <Text accessibilityRole="header" style={styles.topicModalTitle}>
            {words.newTopic}
          </Text>
        </View>
      </SheetHead>
      <View style={styles.topicModalField}>
        <TextInput
          testID="topic-add-input"
          value={draft}
          onChangeText={setDraft}
          placeholder={words.newTopicName}
          placeholderTextColor={palette.muted}
          maxLength={MAX_TOPIC_NAME}
          autoFocus
          returnKeyType="done"
          onSubmitEditing={submit}
          style={styles.topicAddInput}
        />
      </View>
      <View style={styles.topicModalButtons}>
        <Pressable
          testID="topic-add-cancel"
          accessibilityRole="button"
          onPress={() => sheetStore.leave(id, onClose)}
          style={styles.topicModalCancel}
        >
          <Text style={styles.topicModalCancelText}>{words.cancel}</Text>
        </Pressable>
        <Pressable
          testID="topic-add-submit"
          accessibilityRole="button"
          accessibilityLabel={words.createTopic}
          disabled={!ready}
          onPress={submit}
          style={ready ? styles.topicModalSubmit : styles.topicAddButtonOff}
        >
          <Text
            style={
              ready ? styles.topicModalSubmitText : styles.topicAddButtonOffText
            }
          >
            {words.createTopic}
          </Text>
        </Pressable>
      </View>
    </ModalSheet>
  );
}

function TopicMark({
  testID,
  active,
  unread,
  slotted,
  styles,
  scheme,
}: {
  readonly testID: string;
  readonly active: boolean;
  readonly unread: boolean;
  readonly slotted: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (!active && !unread) {
    return null;
  }
  const palette = palettes[scheme];
  return (
    <View testID={testID} style={slotted ? styles.topicRowMark : undefined}>
      {active ? (
        <Ionicons name="checkmark" size={ICON_SMALL} color={palette.primary} />
      ) : (
        <View style={styles.topicRowDot} />
      )}
    </View>
  );
}

function TopicItem({
  testID,
  removeTestID,
  title,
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
        <Text style={styles.topicRowText} numberOfLines={1}>
          {title}
        </Text>
        <TopicMark
          testID={`${testID}-mark`}
          active={active}
          unread={showUnread}
          slotted={onRemove === undefined}
          styles={styles}
          scheme={scheme}
        />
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
