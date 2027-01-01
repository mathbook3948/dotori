import {
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type ReactNode,
  type RefObject,
} from "react";
import { useRouter, type Href } from "expo-router";
import { FlatList, Keyboard, Pressable, Text, View } from "react-native";
import { GestureDetector } from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { usePanGesture } from "../fingers";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { tick } from "../feel";
import { glance } from "../glance";
import { FIND } from "../find/where";
import type { TopicInfo } from "../link/link";
import { MEMORY } from "../memory/where";
import { persona } from "../persona";
import { ROUTINES } from "../routines/where";
import { SKILLS } from "../skills/where";
import { menu } from "../menu";
import { POINTED } from "../pointer";
import { useWide } from "../room";
import { Press } from "../page/Press";
import { VeilBy, type Shown } from "../page/Veil";
import { motion, palettes, placed, size as sizes, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { ICON, type Sheet } from "./look";
import { Shelf } from "./Shelf";
import { STAY_STILL } from "./pull";
import { START_SLIDE, landsOpen, slidTo } from "./slide";
import { Glass } from "./Glass";
import type { Point } from "./store";
import { TopicItem } from "./TopicItem";
import { TopicMenu, type Channel, type More } from "./TopicMenu";
import { TopicRows } from "./TopicRows";
import { InstructionsSheet, TopicModals, type Removed } from "./TopicSheets";
import { find } from "../find";
import { chat } from ".";

type Place = {
  readonly id: string;
  readonly icon: Glyph;
  readonly name: "routines" | "memory" | "skills";
  readonly to: string;
};

const PLACES: readonly Place[] = [
  {
    id: "routines",
    icon: "alarm-outline",
    name: "routines",
    to: ROUTINES,
  },
  {
    id: "memory",
    icon: "document-text-outline",
    name: "memory",
    to: MEMORY,
  },
  {
    id: "skills",
    icon: "book-outline",
    name: "skills",
    to: SKILLS,
  },
];

const SHADE = 24;
const SLIDE = {
  duration: Number.parseInt(motion.greet.duration, 10),
  easing: Easing.out(Easing.cubic),
};

export type Siding = {
  readonly open: boolean;
  readonly shown: Shown;
  readonly wide: number;
  readonly more: More | null;
  readonly setMore: (more: More | null) => void;
  readonly show: () => void;
  readonly shut: () => void;
  readonly leave: () => void;
  readonly asks: boolean;
  readonly begins: (act: () => void) => void;
  readonly dragged: (moved: number) => void;
  readonly dropped: (
    moved: number,
    velocity: number,
    canceled: boolean,
  ) => void;
};

export function useSiding(wide: number, onShut: () => void): Siding {
  const open = useSyncExternalStore(menu.subscribe, menu.snapshot);
  const shown = useSharedValue(menu.snapshot() ? 1 : 0);
  const [more, setMore] = useState<More | null>(null);
  const desk = useWide();

  function slideShut() {
    Keyboard.dismiss();
    setMore(null);
    shown.set(withTiming(0, SLIDE));
  }

  function slideBack() {
    slideShut();
    if (desk && POINTED) {
      onShut();
    }
  }

  function show() {
    Keyboard.dismiss();
    if (!menu.snapshot()) {
      glance.refresh();
    }
    shown.set(withTiming(1, SLIDE));
    menu.open(slideBack);
  }

  function shut() {
    slideBack();
    menu.close();
  }

  function leave() {
    slideShut();
    menu.close();
  }

  return {
    open,
    shown,
    wide,
    more,
    setMore,
    show,
    shut,
    leave,
    asks: open || desk,
    begins(act) {
      if (desk) {
        leave();
      }
      act();
    },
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
  arranges,
  instructs,
  defaultInstructions,
  defaultUnread,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly siding: Siding;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly connected: boolean;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly arranges: boolean;
  readonly instructs: boolean;
  readonly defaultInstructions: string;
  readonly defaultUnread: boolean;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const {
    open,
    shown,
    wide,
    more,
    setMore,
    shut,
    leave,
    begins,
    dragged,
    dropped,
  } = siding;
  const [adding, setAdding] = useState(false);
  const [instructing, setInstructing] = useState<Channel | null>(null);
  const [removing, setRemoving] = useState<Removed | null>(null);

  const pan = usePanGesture({
    runOnJS: true,
    touchAction: "pan-y",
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
    transform: [{ translateX: (shown.get() - 1) * (wide + SHADE) }],
  }));

  function selectTopic(target: string | null) {
    if (chat.openTopic(target)) {
      find.leave();
      tick();
      shut();
    }
  }

  function submitAdd(name: string) {
    if (connected && chat.addTopic(name)) {
      shut();
    }
  }

  function confirmRemove(target: Removed) {
    if (connected) {
      chat.removeTopic(target.id);
      shut();
    }
  }

  const modalsActive = siding.asks && connected;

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
                <DrawerBody
                  name={look.name}
                  styles={styles}
                  scheme={scheme}
                  onLeave={leave}
                >
                  <TopicsSection
                    connected={connected}
                    defaultTitle={look.name}
                    topic={topic}
                    topics={topics}
                    arranges={arranges}
                    instructs={instructs}
                    defaultInstructions={defaultInstructions}
                    defaultUnread={defaultUnread}
                    opened={more?.topic.id}
                    onAdd={() => begins(() => setAdding(connected))}
                    onSelect={selectTopic}
                    onMore={(target, at) => setMore({ topic: target, at })}
                    styles={styles}
                    scheme={scheme}
                  />
                </DrawerBody>
              </SafeAreaView>
            </Glass>
          </Animated.View>
        </View>
      </GestureDetector>
      {more === null ? null : (
        <TopicMenu
          more={more}
          wide={wide}
          instructs={instructs}
          styles={styles}
          scheme={scheme}
          onInstruct={(target) => begins(() => setInstructing(target))}
          onRemove={(target) => begins(() => setRemoving(target))}
          onClose={() => setMore(null)}
        />
      )}
      {instructing === null ? null : (
        <InstructionsSheet
          target={instructing}
          kept={
            instructing.id === null
              ? defaultInstructions
              : (topics.find((item) => item.id === instructing.id)
                  ?.instructions ?? instructing.instructions)
          }
          connected={connected}
          styles={styles}
          onClose={() => setInstructing(null)}
        />
      )}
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

function DrawerBody({
  name,
  styles,
  scheme,
  onLeave,
  children,
}: {
  readonly name: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onLeave: () => void;
  readonly children: ReactNode;
}) {
  const router = useRouter();
  const wide = useWide();
  const palette = palettes[scheme];

  function going(to: () => Href) {
    return () => {
      tick();
      onLeave();
      router.navigate(to());
    };
  }

  if (wide) {
    return (
      <Shelf styles={styles} scheme={scheme} onLeave={onLeave}>
        {children}
      </Shelf>
    );
  }
  return (
    <>
      <View style={styles.placesHead}>
        <Text style={styles.placesName}>{name}</Text>
        <Pressable
          testID="place-find"
          accessibilityRole="button"
          accessibilityLabel={words.findMessages}
          onPress={going(() => FIND)}
          style={styles.iconButton}
        >
          <Icon name="search" size={ICON} color={palette.text} />
        </Pressable>
      </View>
      <FlatList
        testID="places-list"
        data={PLACES}
        keyExtractor={(place) => place.id}
        style={styles.placesList}
        contentContainerStyle={styles.placesListContent}
        bounces={false}
        alwaysBounceVertical={false}
        showsVerticalScrollIndicator={false}
        ListHeaderComponent={<>{children}</>}
        renderItem={({ item: place }) => (
          <Pressable
            testID={`place-${place.id}`}
            accessibilityRole="button"
            onPress={going(() => place.to)}
            style={styles.placeRow}
          >
            <Icon name={place.icon} size={ICON} color={palette.text} />
            <Text style={styles.placeText}>{words[place.name]}</Text>
          </Pressable>
        )}
      />
      <View style={styles.placesFoot}>
        <Pressable
          testID="place-settings"
          accessibilityRole="button"
          onPress={going(() => SETTINGS)}
          style={styles.placeRow}
        >
          <Icon name="settings-outline" size={ICON} color={palette.text} />
          <Text style={styles.placeText}>{words.settings}</Text>
        </Pressable>
      </View>
    </>
  );
}

function TopicsSection({
  connected,
  defaultTitle,
  topic,
  topics,
  arranges,
  instructs,
  defaultInstructions,
  defaultUnread,
  opened,
  onAdd,
  onSelect,
  onMore,
  styles,
  scheme,
}: {
  readonly connected: boolean;
  readonly defaultTitle: string;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly arranges: boolean;
  readonly instructs: boolean;
  readonly defaultInstructions: string;
  readonly defaultUnread: boolean;
  readonly opened: string | null | undefined;
  readonly onAdd: () => void;
  readonly onSelect: (target: string | null) => void;
  readonly onMore: (target: Channel, touch: Point) => void;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const palette = palettes[scheme];
  const desk = useWide();

  return (
    <View testID="place-topics">
      <View style={styles.topicHead}>
        <Icon
          name="chatbubble-outline"
          size={ICON}
          wideSize={sizes["channel-icon"]}
          color={desk ? palette.muted : palette.text}
        />
        <Text style={styles.topicHeadText}>{words.topics}</Text>
        <Press
          testID="topic-add"
          label={words.newTopic}
          disabled={!connected}
          onPress={onAdd}
          styles={styles}
          look="topicAddIcon"
        >
          <Icon
            name="add"
            size={ICON}
            wideSize={sizes["channel-icon"]}
            color={connected ? palette.muted : palette.line}
          />
        </Press>
      </View>
      <View style={styles.topicPlace}>
        <TopicItem
          testID="topic-default"
          title={defaultTitle}
          active={topic === null}
          unread={defaultUnread}
          opened={opened === null}
          connected={connected}
          styles={styles}
          scheme={scheme}
          onSelect={() => onSelect(null)}
          moreTestID="topic-more-default"
          onMore={
            instructs
              ? (touch) => {
                  tick();
                  onMore(
                    {
                      id: null,
                      name: defaultTitle,
                      instructions: defaultInstructions,
                    },
                    touch,
                  );
                }
              : undefined
          }
        />
      </View>
      <TopicRows
        topic={topic}
        topics={topics}
        connected={connected}
        opened={opened}
        arranges={arranges}
        styles={styles}
        scheme={scheme}
        onSelect={onSelect}
        onMore={onMore}
      />
      <View style={styles.topicDivider} />
    </View>
  );
}
