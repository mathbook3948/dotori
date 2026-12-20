import { Ionicons, MaterialCommunityIcons } from "@expo/vector-icons";
import { getStringAsync } from "expo-clipboard";
import { useRouter } from "expo-router";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type ReactNode,
} from "react";
import {
  FlatList,
  Image,
  Pressable,
  Text,
  TextInput,
  View,
  type LayoutChangeEvent,
} from "react-native";
import {
  GestureDetector,
  useCompetingGestures,
  usePanGesture,
  usePinchGesture,
  useSimultaneousGestures,
  useTapGesture,
} from "react-native-gesture-handler";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import Animated, {
  useAnimatedStyle,
  useSharedValue,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { ICON, POINTER, sheets, type Sheet } from "../chat/look";
import { tick } from "../feel";
import { palettes, placed } from "../theme";
import { words } from "../words";
import {
  clickLines,
  holdLines,
  keyLines,
  letGoLine,
  moveLine,
  textLine,
  typedLines,
  wheelLine,
  type OnPage,
} from "./screen";
import { Glass } from "../chat/Glass";
import { PickerSheet } from "./PickerSheet";
import { SiteLogin } from "./SiteLogin";
import {
  WHOLE,
  kept,
  nudged,
  onPage,
  pageMoved,
  panned,
  pointed,
  shownIn,
  unzoomed,
  zoomed,
  type Area,
  type View as Shown,
} from "./touch";
import { browser } from ".";

const LOOK = "dark";
const HOLD_TO_DRAG_MS = 400;

export function BrowserScreen() {
  const styles = sheets[LOOK];
  const palette = palettes[LOOK];
  const shown = useSyncExternalStore(browser.subscribe, browser.snapshot);
  const router = useRouter();
  const keys = useRef<ComponentRef<typeof TextInput>>(null);
  const view = useRef<Shown>(WHOLE);
  const held = useRef<OnPage | null>(null);
  const dragged = useRef<OnPage | null>(null);
  const zoom = useSharedValue(1);
  const shiftX = useSharedValue(0);
  const shiftY = useSharedValue(0);
  const [area, setArea] = useState<Area | null>(null);
  const [typed, setTyped] = useState("");
  const [typing, setTyping] = useState(false);
  const [trackpad, setTrackpad] = useState(false);
  const [pointer, setPointer] = useState<OnPage | null>(null);
  const pointerAt = useRef<OnPage | null>(null);
  const [menu, setMenu] = useState(false);
  const [howTo, setHowTo] = useState(false);
  const picture = shown.picture;

  const staged = useAnimatedStyle(() => ({
    transform: [
      { translateX: shiftX.get() },
      { translateY: shiftY.get() },
      { scale: zoom.get() },
    ],
  }));

  function show(next: Shown) {
    view.current = next;
    zoom.set(next.zoom);
    shiftX.set(next.x);
    shiftY.set(next.y);
  }

  function laid(event: LayoutChangeEvent) {
    const { width, height } = event.nativeEvent.layout;
    setArea({ width, height });
    show(kept(view.current, { width, height }));
  }

  function point(at: OnPage) {
    pointerAt.current = at;
    setPointer(at);
  }

  function under(x: number, y: number): OnPage | null {
    if (area === null || picture === null) {
      return null;
    }
    return onPage(unzoomed({ x, y }, view.current), area, picture);
  }

  function aimed(x: number, y: number): OnPage | null {
    return trackpad ? pointerAt.current : under(x, y);
  }

  function click(x: number, y: number) {
    const at = aimed(x, y);
    if (at !== null) {
      point(at);
      browser.input(clickLines(at, "left"));
    }
  }

  function byPage(x: number, y: number): OnPage | null {
    if (area === null || picture === null) {
      return null;
    }
    return pageMoved(
      { x: x / view.current.zoom, y: y / view.current.zoom },
      area,
      picture,
    );
  }

  function nudge(x: number, y: number): OnPage | null {
    const from = pointerAt.current;
    const by = byPage(x, y);
    if (from === null || picture === null || by === null) {
      return null;
    }
    return nudged(from, by, picture);
  }

  function scroll(x: number, y: number, moved: OnPage) {
    const at = under(x, y);
    const by = byPage(moved.x, moved.y);
    if (at !== null && by !== null) {
      browser.input([wheelLine(at, -by.x, -by.y)]);
    }
  }

  const tap = useTapGesture({
    runOnJS: true,
    onActivate(event) {
      click(event.x, event.y);
    },
  });

  const drag = usePanGesture({
    runOnJS: true,
    maxPointers: 1,
    activateAfterLongPress: HOLD_TO_DRAG_MS,
    onActivate(event) {
      const at = aimed(event.x, event.y);
      dragged.current = null;
      if (at !== null) {
        tick();
        point(at);
        held.current = at;
      }
    },
    onUpdate(event) {
      const from = held.current;
      if (from === null) {
        return;
      }
      if (dragged.current === null) {
        dragged.current = from;
        browser.input(holdLines(from));
      }
      const at = trackpad
        ? nudge(event.changeX, event.changeY)
        : under(event.x, event.y);
      if (at !== null) {
        dragged.current = at;
        point(at);
        browser.input([moveLine(at)]);
      }
    },
    onDeactivate(event) {
      const from = held.current;
      const to = dragged.current;
      held.current = null;
      dragged.current = null;
      if (to !== null) {
        browser.input([letGoLine(to)]);
      } else if (from !== null && !event.canceled) {
        browser.input(clickLines(from, "right"));
      }
    },
  });

  const slide = usePanGesture({
    runOnJS: true,
    maxPointers: 1,
    onUpdate(event) {
      if (trackpad) {
        const at = nudge(event.changeX, event.changeY);
        if (at !== null) {
          point(at);
          browser.input([moveLine(at)]);
        }
        return;
      }
      if (view.current.zoom > 1 && area !== null) {
        show(
          panned(view.current, { x: event.changeX, y: event.changeY }, area),
        );
        return;
      }
      scroll(event.x, event.y, { x: event.changeX, y: event.changeY });
    },
  });

  const twoSlide = usePanGesture({
    runOnJS: true,
    minPointers: 2,
    onUpdate(event) {
      scroll(event.x, event.y, { x: event.changeX, y: event.changeY });
    },
  });

  const pinch = usePinchGesture({
    runOnJS: true,
    onUpdate(event) {
      if (area !== null) {
        show(
          zoomed(
            view.current,
            { x: event.focalX, y: event.focalY },
            event.scaleChange,
            area,
          ),
        );
      }
    },
  });

  const touch = useCompetingGestures(
    tap,
    useSimultaneousGestures(pinch, twoSlide),
    drag,
    slide,
  );

  function done() {
    tick();
    router.back();
  }

  function keyboard() {
    tick();
    if (typing) {
      keys.current?.blur();
    } else {
      keys.current?.focus();
    }
  }

  async function paste() {
    tick();
    const copied = await getStringAsync();
    if (copied !== "") {
      browser.input([textLine(copied)]);
    }
  }

  function type(next: string) {
    browser.input(typedLines(typed, next));
    setTyped(next);
  }

  function erase(key: string) {
    if (key === "Backspace" && typed === "") {
      browser.input(keyLines("Backspace"));
    }
  }

  function enter() {
    browser.input(keyLines("Enter"));
    setTyped("");
  }

  function closed() {
    setTyping(false);
    setTyped("");
  }

  function openMenu() {
    tick();
    setMenu(!menu);
  }

  function turnTrackpad() {
    tick();
    setMenu(false);
    setTrackpad(!trackpad);
    if (pointerAt.current === null && picture !== null) {
      point({ x: picture.width / 2, y: picture.height / 2 });
    }
  }

  function center() {
    tick();
    setMenu(false);
    if (picture === null) {
      return;
    }
    const at = { x: picture.width / 2, y: picture.height / 2 };
    point(at);
    browser.input([moveLine(at)]);
  }

  function openHowTo() {
    tick();
    setMenu(false);
    setHowTo(true);
  }

  function closeHowTo() {
    tick();
    setHowTo(false);
  }

  const waiting = shown.mode === "waiting";
  const picker = shown.picker;
  const login = shown.login;
  const image =
    area === null || picture === null ? null : shownIn(area, picture);
  const marked =
    !trackpad || pointer === null || area === null || picture === null
      ? null
      : pointed(pointer, area, picture);

  return (
    <SafeAreaView
      testID="browser-screen"
      edges={["top", "bottom"]}
      style={styles.browserScreen}
    >
      <KeyboardAvoidingView behavior="padding" style={styles.browserScreen}>
        <View style={styles.browserHead}>
          <Round
            id="back"
            label={words.back}
            on={false}
            onPress={done}
            styles={styles}
          >
            <Ionicons name="chevron-back" size={ICON} color={palette.text} />
          </Round>
          <View style={styles.browserSpace} />
          <Round
            id="browser-how-to"
            label={words.howTo}
            on={howTo}
            onPress={openHowTo}
            styles={styles}
          >
            <Ionicons name="help" size={ICON} color={palette.text} />
          </Round>
          <Round
            id="browser-more"
            label={words.browserMore}
            on={menu}
            onPress={openMenu}
            styles={styles}
          >
            <Ionicons
              name="ellipsis-horizontal"
              size={ICON}
              color={palette.text}
            />
          </Round>
        </View>
        <GestureDetector gesture={touch}>
          <View
            testID="browser-page"
            onLayout={laid}
            style={styles.browserArea}
          >
            <Animated.View style={[styles.browserStage, staged]}>
              {image === null || picture === null ? null : (
                <Image
                  testID="browser-shot"
                  source={{ uri: picture.uri }}
                  style={[styles.browserShot, placed(image)]}
                />
              )}
              {marked === null ? null : (
                <View
                  testID="browser-pointer"
                  pointerEvents="none"
                  style={[
                    styles.browserPointer,
                    placed({ left: marked.x, top: marked.y }),
                  ]}
                >
                  <MaterialCommunityIcons
                    name="cursor-default"
                    size={POINTER}
                    color={palette.text}
                  />
                </View>
              )}
            </Animated.View>
            {waiting ? (
              <View style={styles.browserWaiting}>
                <Text style={styles.browserWaitingText}>{words.taking}</Text>
              </View>
            ) : null}
          </View>
        </GestureDetector>
        <View style={styles.browserFoot}>
          <TextInput
            ref={keys}
            testID="browser-keys"
            value={typed}
            onChangeText={type}
            onKeyPress={(event) => erase(event.nativeEvent.key)}
            onSubmitEditing={enter}
            onFocus={() => setTyping(true)}
            onBlur={closed}
            submitBehavior="submit"
            autoCapitalize="none"
            autoCorrect={false}
            autoComplete="off"
            importantForAutofill="no"
            keyboardType="visible-password"
            spellCheck={false}
            style={styles.browserKeys}
          />
          <Round
            id="browser-paste"
            label={words.paste}
            on={false}
            onPress={() => void paste()}
            styles={styles}
          >
            <Ionicons
              name="clipboard-outline"
              size={ICON}
              color={palette.text}
            />
          </Round>
          <Pressable
            testID="browser-done"
            accessibilityRole="button"
            onPress={done}
            style={styles.browserDone}
          >
            <Text style={styles.browserDoneText}>{words.browserDone}</Text>
          </Pressable>
          <Round
            id="browser-keyboard"
            label={typing ? words.keyboardAway : words.keyboard}
            on={typing}
            onPress={keyboard}
            styles={styles}
          >
            {typing ? (
              <Ionicons name="chevron-down" size={ICON} color={palette.text} />
            ) : (
              <MaterialCommunityIcons
                name="keyboard-outline"
                size={ICON}
                color={palette.text}
              />
            )}
          </Round>
        </View>
        {menu ? (
          <Glass styles={styles} scheme={LOOK} shape="browserMenu">
            <View testID="browser-menu">
              <Pressable
                testID="browser-trackpad"
                role="switch"
                aria-checked={trackpad}
                onPress={turnTrackpad}
                style={styles.browserMenuRow}
              >
                <MaterialCommunityIcons
                  name={trackpad ? "cursor-default" : "cursor-default-outline"}
                  size={ICON}
                  color={palette.text}
                />
                <Text style={styles.browserMenuText}>{words.trackpad}</Text>
              </Pressable>
              <Pressable
                testID="browser-center"
                accessibilityRole="button"
                onPress={center}
                style={styles.browserMenuRow}
              >
                <MaterialCommunityIcons
                  name="image-filter-center-focus"
                  size={ICON}
                  color={palette.text}
                />
                <Text style={styles.browserMenuText}>
                  {words.centerPointer}
                </Text>
              </Pressable>
            </View>
          </Glass>
        ) : null}
        {picker === null ? null : (
          <View style={styles.browserSheet}>
            <PickerSheet key={picker.id} picker={picker} styles={styles} />
          </View>
        )}
        {login === null ? null : (
          <View style={styles.browserSheet}>
            <SiteLogin key={login.id} login={login} styles={styles} />
          </View>
        )}
        {howTo ? (
          <View testID="browser-how-to-sheet" style={styles.browserHowTo}>
            <View style={styles.browserHowToHead}>
              <Text accessibilityRole="header" style={styles.browserHowToTitle}>
                {words.howTo}
              </Text>
              <Round
                id="browser-how-to-close"
                label={words.close}
                on={false}
                onPress={closeHowTo}
                styles={styles}
              >
                <Ionicons name="close" size={ICON} color={palette.text} />
              </Round>
            </View>
            <FlatList
              data={words.howToSteps}
              keyExtractor={(step) => step.id}
              renderItem={({ item }) => (
                <View style={styles.browserHowToStep}>
                  <Text style={styles.browserHowToName}>{item.title}</Text>
                  <Text style={styles.browserHowToBody}>{item.body}</Text>
                </View>
              )}
              ItemSeparatorComponent={() => (
                <View style={styles.browserHowToGap} />
              )}
            />
          </View>
        ) : null}
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

function Round({
  id,
  label,
  on,
  onPress,
  styles,
  children,
}: {
  readonly id: string;
  readonly label: string;
  readonly on: boolean;
  readonly onPress: () => void;
  readonly styles: Sheet;
  readonly children: ReactNode;
}) {
  return (
    <Glass styles={styles} scheme={LOOK} shape="browserRound">
      <Pressable
        testID={id}
        accessibilityRole="button"
        accessibilityLabel={label}
        aria-pressed={on}
        onPress={onPress}
        style={on ? styles.browserRoundOn : styles.browserRoundPress}
      >
        {children}
      </Pressable>
    </Glass>
  );
}
