import { Ionicons } from "@expo/vector-icons";
import { Camera } from "expo-camera";
import { getStringAsync } from "expo-clipboard";
import { useRouter } from "expo-router";
import { useState, useSyncExternalStore, type ReactNode } from "react";
import {
  ActivityIndicator,
  Pressable,
  Text,
  TextInput,
  View,
} from "react-native";
import Animated from "react-native-reanimated";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import type { JoinFailure } from "../link/pairing";
import { tap } from "../feel";
import { connection, draft, joined, scanning } from "../pc";
import { HOME, SCAN } from "../pc/code";
import { PASTES, SCANS } from "../pc/ways";
import { useWide } from "../room";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { keptTogether } from "../chat/keep";
import { ICON, sheets } from "./look";
import { moving } from "./motion";

const FAILURES = {
  unreadable: "unreadable",
  "other-version": "otherVersion",
  refused: "refused",
  failed: "joinFailed",
} as const satisfies Readonly<Record<JoinFailure, keyof typeof words>>;

export function Joining({
  children,
  onBack,
}: {
  readonly children: ReactNode;
  readonly onBack: () => void;
}) {
  const { joining, failure, blocked } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const router = useRouter();
  const wide = useWide();
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  const code = useSyncExternalStore(draft.subscribe, draft.snapshot);
  const [cameraOff, setCameraOff] = useState(false);
  const said = failure ?? blocked;
  const typed = code.trim() !== "";

  async function join() {
    tap();
    if (await joined(code)) {
      router.dismissTo(HOME);
    }
  }

  async function paste() {
    draft.write(await getStringAsync());
  }

  async function scan() {
    tap();
    const { granted } = await Camera.requestCameraPermissionsAsync();
    setCameraOff(!granted);
    if (granted) {
      scanning.open();
      router.navigate(SCAN);
    }
  }

  function back() {
    tap();
    onBack();
  }

  return (
    <SafeAreaView testID="screen" style={styles.screen}>
      <KeyboardAvoidingView
        behavior="padding"
        style={wide ? styles.pageWide : styles.page}
      >
        <View style={wide ? styles.joinPageWide : styles.joinPage}>
          {children}
          <Animated.View style={moving.forward}>
            <Text style={styles.title}>{words.connectTitle}</Text>
            <Text style={styles.hint}>
              {keptTogether(SCANS ? words.connectHint : words.connectByLink)}
            </Text>
            <Text style={styles.label}>{words.code}</Text>
            <View style={failure === null ? styles.field : styles.fieldWrong}>
              <TextInput
                testID="code"
                style={styles.input}
                value={code}
                onChangeText={draft.write}
                placeholderTextColor={palette.muted}
                autoCapitalize="none"
                autoCorrect={false}
                editable={!joining}
              />
              {PASTES ? (
                <Pressable
                  testID="paste"
                  accessibilityRole="button"
                  accessibilityLabel={words.paste}
                  onPress={paste}
                  disabled={joining}
                  style={styles.iconButton}
                >
                  <Ionicons
                    name="clipboard-outline"
                    size={ICON}
                    color={palette.muted}
                  />
                </Pressable>
              ) : null}
            </View>
            {said === null ? null : (
              <Text testID="failure" style={styles.failure}>
                {keptTogether(words[FAILURES[said]])}
              </Text>
            )}
            {cameraOff ? (
              <Text testID="camera-off" style={styles.failure}>
                {keptTogether(words.cameraOff)}
              </Text>
            ) : null}
          </Animated.View>
        </View>
        <View style={[wide ? styles.footWide : styles.foot, styles.buttons]}>
          <Pressable
            testID="back"
            accessibilityRole="button"
            onPress={back}
            disabled={joining}
            style={styles.back}
          >
            <Text style={styles.backText}>{words.back}</Text>
          </Pressable>
          <Going joining={joining} typed={typed} onJoin={join} onScan={scan} />
        </View>
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}

function Going({
  joining,
  typed,
  onJoin,
  onScan,
}: {
  readonly joining: boolean;
  readonly typed: boolean;
  readonly onJoin: () => void;
  readonly onScan: () => void;
}) {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  return typed || !SCANS ? (
    <Pressable
      testID="join"
      accessibilityRole="button"
      accessibilityState={{ disabled: joining || !typed }}
      disabled={joining || !typed}
      onPress={onJoin}
      style={styles.main}
    >
      {joining ? (
        <ActivityIndicator color={palette.canvas} />
      ) : (
        <Text style={styles.mainText}>{words.join}</Text>
      )}
    </Pressable>
  ) : (
    <Pressable
      testID="scan"
      accessibilityRole="button"
      onPress={onScan}
      style={styles.main}
    >
      <Ionicons name="qr-code-outline" size={ICON} color={palette.canvas} />
      <Text style={styles.mainText}>{words.scan}</Text>
    </Pressable>
  );
}
