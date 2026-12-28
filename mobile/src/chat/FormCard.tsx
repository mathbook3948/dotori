import { Ionicons } from "@expo/vector-icons";
import { useState } from "react";
import { Pressable, Text, TextInput, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { keptTogether } from "./keep";
import { ICON, type Sheet } from "./look";
import { moving } from "./motion";
import type { Filling } from "./store";
import { chat } from ".";

export function FormCard({
  card,
  styles,
  scheme,
}: {
  readonly card: Filling;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  const { form } = card;
  const palette = palettes[scheme];

  if (card.said !== null) {
    return (
      <View testID="form-came" style={styles.outcome}>
        <Ionicons
          name="lock-closed-outline"
          size={ICON}
          color={palette.muted}
        />
        <Text style={styles.outcomeText}>{keptTogether(card.said)}</Text>
      </View>
    );
  }

  function send(keep: boolean) {
    tick();
    const sent = chat.answerForm(
      form.id,
      keep
        ? Object.fromEntries(
            form.fields.map((field) => [field.id, typed[field.id] ?? ""]),
          )
        : null,
    );
    if (sent) {
      setTyped({});
    }
  }

  return (
    <Animated.View
      testID="form"
      style={[styles.ask, card.fresh ? moving.entering : null]}
    >
      <View style={styles.failedHead}>
        <Ionicons
          name="lock-closed-outline"
          size={ICON}
          color={palette.muted}
        />
        <Text style={styles.formTitle}>{keptTogether(form.title)}</Text>
      </View>
      {form.lines.length === 0 ? null : (
        <Text style={styles.askNote}>
          {keptTogether(form.lines.join("\n"))}
        </Text>
      )}
      {form.fields.map((field) => (
        <View key={field.id} style={styles.askRow}>
          <Text style={styles.askLabel}>{field.label}</Text>
          <TextInput
            testID={`form-${field.id}`}
            value={typed[field.id] ?? ""}
            onChangeText={(text) => setTyped({ ...typed, [field.id]: text })}
            secureTextEntry={field.hidden}
            autoCapitalize="none"
            autoCorrect={false}
            textContentType={field.hidden ? "password" : "username"}
            editable={!card.sent}
            style={styles.formInput}
          />
        </View>
      ))}
      {form.onPc ? (
        <Text style={styles.askNote}>{keptTogether(words.signInOnPc)}</Text>
      ) : null}
      {card.sent ? (
        <Animated.View
          testID="form-working"
          accessibilityRole="progressbar"
          accessibilityLabel={words.thinking}
          style={[styles.dots, moving.breathing]}
        >
          <View style={styles.dot} />
          <View style={styles.dot} />
          <View style={styles.dot} />
        </Animated.View>
      ) : (
        <View style={styles.askButtons}>
          <Pressable
            testID="form-later"
            accessibilityRole="button"
            onPress={() => send(false)}
            style={styles.declineButton}
          >
            <Text style={styles.declineText}>{form.later}</Text>
          </Pressable>
          {form.onPc ? null : (
            <Pressable
              testID="form-keep"
              accessibilityRole="button"
              onPress={() => send(true)}
              style={styles.allowButton}
            >
              <Text style={styles.allowText}>{form.keep}</Text>
            </Pressable>
          )}
        </View>
      )}
    </Animated.View>
  );
}
