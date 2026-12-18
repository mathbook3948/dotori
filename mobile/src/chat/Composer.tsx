import { Ionicons } from "@expo/vector-icons";
import { GlassView } from "expo-glass-effect";
import { useState } from "react";
import { Pressable, TextInput, View } from "react-native";
import type { Line } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { tap } from "../feel";
import { words } from "../words";
import { GLASS, ICON, INPUT_ROWS, type Sheet } from "./look";
import { quoteOf } from "./quote";
import { QuoteText } from "./Said";
import { chat } from ".";

export function Composer({
  replying,
  ready,
  styles,
  scheme,
}: {
  readonly replying: Line | null;
  readonly ready: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [draft, setDraft] = useState("");
  const palette = palettes[scheme];
  const off = !ready || draft.trim() === "";

  function send() {
    if (chat.say(draft)) {
      tap();
      setDraft("");
    }
  }

  return (
    <View
      testID="composer-area"
      style={[styles.composerArea, ready ? null : styles.waiting]}
    >
      <GlassView
        glassEffectStyle="regular"
        isInteractive
        style={[styles.composer, GLASS ? null : styles.solid]}
      >
        {replying === null ? null : (
          <View testID="replying" style={styles.replying}>
            <View style={styles.replyingSaid}>
              <QuoteText
                quote={quoteOf(replying)}
                styles={styles}
                scheme={scheme}
              />
            </View>
            <Pressable
              testID="reply-off"
              accessibilityRole="button"
              accessibilityLabel={words.replyOff}
              onPress={chat.stopReplying}
              style={styles.iconButton}
            >
              <Ionicons name="close" size={ICON} color={palette.muted} />
            </Pressable>
          </View>
        )}
        <View style={styles.typing}>
          <TextInput
            testID="composer"
            style={styles.input}
            value={draft}
            onChangeText={setDraft}
            placeholder={words.message}
            placeholderTextColor={palette.muted}
            multiline
            rows={INPUT_ROWS}
          />
          <Pressable
            testID="send"
            accessibilityRole="button"
            accessibilityLabel={words.send}
            accessibilityState={{ disabled: off }}
            disabled={off}
            onPress={send}
            style={off ? styles.sendOff : styles.send}
          >
            <Ionicons
              name="arrow-up"
              size={ICON}
              color={off ? palette.muted : palette.canvas}
            />
          </Pressable>
        </View>
      </GlassView>
    </View>
  );
}
