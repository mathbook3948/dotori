import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import type { Scheme } from "../theme";
import { words } from "../words";
import { CameView } from "./CameView";
import { keptTogether } from "./keep";
import { moving, type Sheet } from "./look";
import type { Asking } from "./store";
import { chat } from ".";

export function AskCard({
  card,
  styles,
  scheme,
}: {
  readonly card: Asking;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { ask, answer } = card;
  const open = answer === "waiting" || answer === "sent";
  return (
    <Animated.View
      testID="ask"
      style={[open ? styles.askOpen : styles.ask, moving.entering]}
    >
      <Text style={styles.askTitle}>{keptTogether(ask.title)}</Text>
      {ask.rows.map((row) => (
        <View key={row.id} style={styles.askRow}>
          <Text style={styles.askLabel}>{row.label}</Text>
          <Text style={row.code ? styles.askCode : styles.askValue}>
            {row.code ? row.value : keptTogether(row.value)}
          </Text>
        </View>
      ))}
      {ask.cut ? (
        <Text style={styles.askNote}>{keptTogether(words.cut)}</Text>
      ) : null}
      <Ending card={card} styles={styles} scheme={scheme} />
    </Animated.View>
  );
}

function Ending({
  card,
  styles,
  scheme,
}: {
  readonly card: Asking;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const { ask, answer, came } = card;
  if (answer === "declined") {
    return (
      <View style={styles.pillRow}>
        <View style={styles.pill}>
          <Text testID="ask-ended" style={styles.pillText}>
            {words.declined}
          </Text>
        </View>
      </View>
    );
  }
  if (answer === "lapsed") {
    return (
      <View style={styles.pillRow}>
        <View style={styles.warnPill}>
          <Text testID="ask-ended" style={styles.warnPillText}>
            {keptTogether(words.expired)}
          </Text>
        </View>
      </View>
    );
  }
  if (answer === "done") {
    return came === null ? null : (
      <CameView came={came} styles={styles} scheme={scheme} />
    );
  }
  if (answer !== "waiting") {
    return (
      <Animated.View
        testID="ask-working"
        accessibilityRole="progressbar"
        accessibilityLabel={words.thinking}
        style={[styles.dots, moving.breathing]}
      >
        <View style={styles.dot} />
        <View style={styles.dot} />
        <View style={styles.dot} />
      </Animated.View>
    );
  }
  if (!ask.answerable) {
    return <Text style={styles.askNote}>{keptTogether(words.answerOnPc)}</Text>;
  }

  function decide(ok: boolean) {
    tick();
    chat.decide(ask.id, ok);
  }

  return (
    <View style={styles.askButtons}>
      <Pressable
        testID="decline"
        accessibilityRole="button"
        onPress={() => decide(false)}
        style={styles.declineButton}
      >
        <Text style={styles.declineText}>{words.decline}</Text>
      </Pressable>
      <Pressable
        testID="allow"
        accessibilityRole="button"
        accessibilityState={{ disabled: ask.cut }}
        disabled={ask.cut}
        onPress={() => decide(true)}
        style={ask.cut ? styles.allowOff : styles.allowButton}
      >
        <Text style={styles.allowText}>{words.allow}</Text>
      </Pressable>
    </View>
  );
}
