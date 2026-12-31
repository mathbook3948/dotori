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
import { Pressable, Text, TextInput, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import { Glass } from "../chat/Glass";
import { ICON, sheets, type Sheet } from "../chat/look";
import { tick } from "../feel";
import { useWide } from "../room";
import { palettes } from "../theme";
import { words } from "../words";
import { BrowserStage } from "./BrowserStage";
import { HowTo } from "./HowTo";
import { PickerSheet } from "./PickerSheet";
import { SiteLogin } from "./SiteLogin";
import {
  keyLines,
  moveLine,
  textLine,
  typedLines,
  type OnPage,
} from "./screen";
import { browser } from ".";

const LOOK = "dark";

export function BrowserScreen() {
  const styles = sheets[LOOK];
  const shown = useSyncExternalStore(browser.subscribe, browser.snapshot);
  const router = useRouter();
  const wide = useWide();
  const [trackpad, setTrackpad] = useState(false);
  const [pointer, setPointer] = useState<OnPage | null>(null);
  const pointerAt = useRef<OnPage | null>(null);
  const [menu, setMenu] = useState(false);
  const [howTo, setHowTo] = useState(false);
  const picture = shown.picture;

  function point(at: OnPage) {
    pointerAt.current = at;
    setPointer(at);
  }

  function readPointer(): OnPage | null {
    return pointerAt.current;
  }

  function done() {
    tick();
    router.back();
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
    setHowTo(false);
  }

  const picker = shown.picker;
  const login = shown.login;

  return (
    <SafeAreaView
      testID="browser-screen"
      edges={["top", "bottom"]}
      style={styles.browserScreen}
    >
      <KeyboardAvoidingView behavior="padding" style={styles.browserScreen}>
        <BrowserHead
          howTo={howTo}
          menu={menu}
          onDone={done}
          onHowTo={openHowTo}
          onMenu={openMenu}
          styles={styles}
        />
        <BrowserStage
          picture={picture}
          waiting={shown.mode === "waiting"}
          trackpad={trackpad}
          pointer={pointer}
          readPointer={readPointer}
          onPoint={point}
          styles={styles}
        />
        <BrowserFoot onDone={done} styles={styles} />
        {menu ? (
          <BrowserMenu
            trackpad={trackpad}
            onTrackpad={turnTrackpad}
            onCenter={center}
            styles={styles}
          />
        ) : null}
        {picker === null ? null : (
          <View style={wide ? styles.browserSheetWide : styles.browserSheet}>
            <PickerSheet key={picker.id} picker={picker} styles={styles} />
          </View>
        )}
        {login === null ? null : (
          <View style={wide ? styles.browserSheetWide : styles.browserSheet}>
            <SiteLogin key={login.id} login={login} styles={styles} />
          </View>
        )}
        {howTo ? <HowTo onClose={closeHowTo} /> : null}
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

function BrowserHead({
  howTo,
  menu,
  onDone,
  onHowTo,
  onMenu,
  styles,
}: {
  readonly howTo: boolean;
  readonly menu: boolean;
  readonly onDone: () => void;
  readonly onHowTo: () => void;
  readonly onMenu: () => void;
  readonly styles: Sheet;
}) {
  const palette = palettes[LOOK];
  return (
    <View style={styles.browserHead}>
      <Round
        id="back"
        label={words.back}
        on={false}
        onPress={onDone}
        styles={styles}
      >
        <Ionicons name="chevron-back" size={ICON} color={palette.text} />
      </Round>
      <View style={styles.browserSpace} />
      <Round
        id="browser-how-to"
        label={words.howTo}
        on={howTo}
        onPress={onHowTo}
        styles={styles}
      >
        <Ionicons name="help" size={ICON} color={palette.text} />
      </Round>
      <Round
        id="browser-more"
        label={words.browserMore}
        on={menu}
        onPress={onMenu}
        styles={styles}
      >
        <Ionicons name="ellipsis-horizontal" size={ICON} color={palette.text} />
      </Round>
    </View>
  );
}

function BrowserFoot({
  onDone,
  styles,
}: {
  readonly onDone: () => void;
  readonly styles: Sheet;
}) {
  const palette = palettes[LOOK];
  const keys = useRef<ComponentRef<typeof TextInput>>(null);
  const [typed, setTyped] = useState("");
  const [typing, setTyping] = useState(false);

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

  return (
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
        <Ionicons name="clipboard-outline" size={ICON} color={palette.text} />
      </Round>
      <Pressable
        testID="browser-done"
        accessibilityRole="button"
        onPress={onDone}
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
  );
}

function BrowserMenu({
  trackpad,
  onTrackpad,
  onCenter,
  styles,
}: {
  readonly trackpad: boolean;
  readonly onTrackpad: () => void;
  readonly onCenter: () => void;
  readonly styles: Sheet;
}) {
  const palette = palettes[LOOK];
  return (
    <Glass styles={styles} scheme={LOOK} shape="browserMenu">
      <View testID="browser-menu">
        <Pressable
          testID="browser-trackpad"
          role="switch"
          aria-checked={trackpad}
          onPress={onTrackpad}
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
          onPress={onCenter}
          style={styles.browserMenuRow}
        >
          <MaterialCommunityIcons
            name="image-filter-center-focus"
            size={ICON}
            color={palette.text}
          />
          <Text style={styles.browserMenuText}>{words.centerPointer}</Text>
        </Pressable>
      </View>
    </Glass>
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
