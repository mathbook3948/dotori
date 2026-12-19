import { Ionicons } from "@expo/vector-icons";
import { getStringAsync } from "expo-clipboard";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import { SafeAreaView } from "react-native-safe-area-context";
import type { JoinFailure } from "../link/pairing";
import { done, tap } from "../feel";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { HOME } from "./code";
import { ICON, sheets } from "./look";
import { connection, draft } from ".";

const FAILURES: Readonly<Record<JoinFailure, string>> = {
  unreadable: words.unreadable,
  "other-version": words.otherVersion,
  refused: words.refused,
  failed: words.joinFailed,
};

export function Connect() {
  const { joining, failure, blocked } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const router = useRouter();
  const scheme = useScheme();
  const styles = sheets[scheme];
  const palette = palettes[scheme];
  const code = useSyncExternalStore(draft.subscribe, draft.snapshot);
  const said = failure ?? blocked;
  const off = joining || code.trim() === "";

  async function join() {
    tap();
    if (await connection.join(code)) {
      done();
      draft.write("");
      router.dismissTo(HOME);
    }
  }

  async function paste() {
    draft.write(await getStringAsync());
  }

  return (
    <SafeAreaView testID="screen" style={styles.screen}>
      <KeyboardAvoidingView behavior="padding" style={styles.page}>
        <Text style={styles.title}>{words.connectTitle}</Text>
        <View style={failure === null ? styles.field : styles.fieldWrong}>
          <TextInput
            testID="code"
            style={styles.input}
            value={code}
            onChangeText={draft.write}
            placeholder={words.code}
            placeholderTextColor={palette.muted}
            autoCapitalize="none"
            autoCorrect={false}
            editable={!joining}
          />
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
        </View>
        {said === null ? null : (
          <Text testID="failure" style={styles.failure}>
            {FAILURES[said]}
          </Text>
        )}
        <Pressable
          testID="join"
          accessibilityRole="button"
          accessibilityState={{ disabled: off }}
          disabled={off}
          onPress={join}
          style={off ? styles.joinOff : styles.join}
        >
          <Text style={off ? styles.joinTextOff : styles.joinText}>
            {joining ? words.joining : words.join}
          </Text>
        </Pressable>
      </KeyboardAvoidingView>
    </SafeAreaView>
  );
}
