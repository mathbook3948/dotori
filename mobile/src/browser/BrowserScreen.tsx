import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
} from "react";
import {
  Image,
  PixelRatio,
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
  useTapGesture,
} from "react-native-gesture-handler";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import { ICON, sheets } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { tick } from "../feel";
import { palettes, placed, useScheme } from "../theme";
import { words } from "../words";
import {
  keyLines,
  tapLines,
  typedLines,
  wheelLine,
  type Picture,
} from "./screen";
import { PickerSheet } from "./PickerSheet";
import { SiteLogin } from "./SiteLogin";
import { onPage, pageMoved, shownIn, type Area } from "./touch";
import { browser } from ".";

export function BrowserScreen() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const shown = useSyncExternalStore(browser.subscribe, browser.snapshot);
  const router = useRouter();
  const keys = useRef<ComponentRef<typeof TextInput>>(null);
  const [area, setArea] = useState<Area | null>(null);
  const [typed, setTyped] = useState("");
  const [typing, setTyping] = useState(false);
  const picture = shown.picture;

  function laid(event: LayoutChangeEvent) {
    const { width, height } = event.nativeEvent.layout;
    const next = { width, height };
    setArea(next);
    browser.size(next, PixelRatio.get());
  }

  function at(x: number, y: number, on: Picture | null) {
    return area === null || on === null ? null : onPage({ x, y }, area, on);
  }

  const tap = useTapGesture({
    runOnJS: true,
    onActivate(event) {
      const point = at(event.x, event.y, picture);
      if (point !== null) {
        browser.input(tapLines(point));
      }
    },
  });

  const pan = usePanGesture({
    runOnJS: true,
    onUpdate(event) {
      const point = at(event.x, event.y, picture);
      if (point === null || area === null || picture === null) {
        return;
      }
      const moved = pageMoved(
        { x: event.changeX, y: event.changeY },
        area,
        picture,
      );
      browser.input([wheelLine(point, -moved.x, -moved.y)]);
    },
  });

  const touch = useCompetingGestures(pan, tap);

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

  const site = siteOf(shown.url);
  const waiting = shown.mode === "waiting";
  const picker = shown.picker;
  const login = shown.login;
  const sheet = picker !== null || login !== null;
  const image =
    area === null || picture === null ? null : shownIn(area, picture);

  return (
    <SafeAreaView
      testID="browser-screen"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <KeyboardAvoidingView behavior="padding" style={styles.screen}>
        <PageHead title={site} styles={styles} scheme={scheme}>
          <Pressable
            testID="browser-done"
            accessibilityRole="button"
            onPress={done}
            style={styles.browserDone}
          >
            <Text style={styles.browserDoneText}>{words.browserDone}</Text>
          </Pressable>
        </PageHead>
        <GestureDetector gesture={touch}>
          <View
            testID="browser-page"
            onLayout={laid}
            style={styles.browserPage}
          >
            {image === null || picture === null ? null : (
              <Image
                testID="browser-shot"
                source={{ uri: picture.uri }}
                style={[styles.browserShot, placed(image)]}
              />
            )}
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
          {sheet ? null : (
            <Pressable
              testID="browser-keyboard"
              accessibilityRole="button"
              accessibilityLabel={words.keyboard}
              aria-pressed={typing}
              onPress={keyboard}
              style={typing ? styles.browserKeyOn : styles.browserKey}
            >
              <Ionicons
                name="keypad-outline"
                size={ICON}
                color={palettes[scheme].text}
              />
            </Pressable>
          )}
        </View>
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
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

function siteOf(url: string | null): string {
  if (url === null) {
    return "";
  }
  const start = url.indexOf("://");
  const rest = start === -1 ? url : url.slice(start + 3);
  const end = rest.indexOf("/");
  return end === -1 ? rest : rest.slice(0, end);
}
