import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore, type ComponentRef, type RefObject } from "react";
import { useRouter, type Href } from "expo-router";
import { FlatList, Keyboard, Pressable, Text, View } from "react-native";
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
import type { Glance, Glimpse } from "../link/link";
import { memory } from "../memory";
import { FACT, MEMORY } from "../memory/where";
import { persona } from "../persona";
import { ROUTINES } from "../routines/where";
import { skills } from "../skills";
import { SKILL, SKILLS } from "../skills/where";
import { menu } from "../menu";
import { VeilBy, type Shown } from "../page/Veil";
import { motion, palettes, placed, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { ICON, type Sheet } from "./look";
import { STAY_STILL } from "./pull";
import { START_SLIDE, landsOpen, slidTo } from "./slide";
import { Glass } from "./Glass";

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
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly siding: Siding;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
}) {
  const router = useRouter();
  const palette = palettes[scheme];
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const glanced = useSyncExternalStore(glance.subscribe, glance.snapshot);
  const { open, shown, wide, shut, dragged, dropped } = siding;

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

  return (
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
                showsVerticalScrollIndicator={false}
                contentContainerStyle={styles.placesList}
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
