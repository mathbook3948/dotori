import { useState, useSyncExternalStore } from "react";
import {
  FlatList,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  View,
} from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import type { Line } from "../link/link";
import {
  palettes,
  rounded,
  spacing,
  typography,
  useScheme,
  type Scheme,
} from "../theme";
import { words } from "../words";
import { chat } from ".";

export function Chat() {
  const { lines } = useSyncExternalStore(chat.subscribe, chat.snapshot);
  const [draft, setDraft] = useState("");
  const scheme = useScheme();
  const styles = sheets[scheme];

  function send() {
    if (chat.say(draft)) {
      setDraft("");
    }
  }

  return (
    <SafeAreaView testID="screen" style={styles.screen}>
      <FlatList
        data={lines}
        keyExtractor={(line) => line.id}
        renderItem={({ item }) => <ChatLine line={item} styles={styles} />}
        contentContainerStyle={styles.lines}
      />
      <View style={styles.composer}>
        <TextInput
          testID="composer"
          style={styles.input}
          value={draft}
          onChangeText={setDraft}
          onSubmitEditing={send}
          placeholder={words.message}
          placeholderTextColor={palettes[scheme].muted}
        />
        <Pressable
          testID="send"
          accessibilityRole="button"
          onPress={send}
          style={styles.send}
        >
          <Text style={styles.sendText}>{words.send}</Text>
        </Pressable>
      </View>
    </SafeAreaView>
  );
}

function ChatLine({
  line,
  styles,
}: {
  readonly line: Line;
  readonly styles: Sheet;
}) {
  return (
    <View
      testID="line"
      style={line.speaker === "owner" ? styles.ownerLine : styles.assistantLine}
    >
      <Text style={styles.lineText}>{line.text}</Text>
    </View>
  );
}

type Sheet = ReturnType<typeof sheet>;

function sheet(scheme: Scheme) {
  const palette = palettes[scheme];
  return StyleSheet.create({
    screen: { flex: 1, backgroundColor: palette.canvas },
    lines: { padding: spacing.lg, gap: spacing.md },
    ownerLine: {
      alignSelf: "flex-end",
      maxWidth: "80%",
      backgroundColor: palette.bubble,
      borderRadius: rounded.xl,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.sm,
    },
    assistantLine: { alignSelf: "flex-start", maxWidth: "90%" },
    lineText: { color: palette.text, ...typography.body },
    composer: {
      flexDirection: "row",
      alignItems: "center",
      gap: spacing.sm,
      margin: spacing.md,
      paddingLeft: spacing.lg,
      paddingRight: spacing.xs,
      paddingVertical: spacing.xs,
      borderRadius: rounded.composer,
      borderWidth: 1,
      borderColor: palette.line,
      backgroundColor: palette.surface,
    },
    input: { flex: 1, color: palette.text, ...typography.body },
    send: {
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
      borderRadius: rounded.full,
      backgroundColor: palette.primary,
    },
    sendText: { color: palette.surface, ...typography.title },
  });
}

const sheets = { light: sheet("light"), dark: sheet("dark") };
