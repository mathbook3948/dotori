import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import type { AskRow } from "../link/link";
import type { Scheme } from "../theme";
import { words } from "../words";
import { CameView } from "./CameView";
import { keptTogether } from "./keep";
import { firstRows } from "./long";
import { LongText, WholeText } from "./LongText";
import type { Sheet } from "./look";
import { moving } from "./motion";
import { OnPc } from "./OnPc";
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
      style={[
        open ? styles.askOpen : styles.ask,
        card.fresh ? moving.entering : null,
      ]}
    >
      <Text style={styles.askTitle}>
        {keptTogether(open ? ask.title : ask.settled)}
        <OnPc testID="ask-pc" pc={ask.pc} styles={styles} />
      </Text>
      {ask.rows.map((row) => (
        <View key={row.id} style={styles.askRow}>
          <Text style={styles.askLabel}>{row.label}</Text>
          <Value row={row} whole={open} styles={styles} scheme={scheme} />
        </View>
      ))}
      {ask.cut ? (
        <Text style={styles.askNote}>{keptTogether(words.cut)}</Text>
      ) : null}
      <Ending card={card} styles={styles} scheme={scheme} />
    </Animated.View>
  );
}

function Value({
  row,
  whole,
  styles,
  scheme,
}: {
  readonly row: AskRow;
  readonly whole: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const look = row.code ? "askCode" : "askValue";
  const shown = firstRows(row.value);
  if (shown === null) {
    return (
      <Text style={styles[look]}>
        {row.code ? row.value : keptTogether(row.value)}
      </Text>
    );
  }
  return whole ? (
    <WholeText text={row.value} look={look} styles={styles} />
  ) : (
    <LongText
      title={row.label}
      text={row.value}
      shown={shown}
      look={look}
      styles={styles}
      scheme={scheme}
    />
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
      <CameView
        title={ask.settled}
        came={came}
        styles={styles}
        scheme={scheme}
      />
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
        onPress={() => decide(true)}
        style={styles.allowButton}
      >
        <Text style={styles.allowText}>{words.allow}</Text>
      </Pressable>
    </View>
  );
}
