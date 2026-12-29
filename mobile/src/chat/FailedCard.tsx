import { Ionicons } from "@expo/vector-icons";
import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import type { Failure } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { keptTogether } from "./keep";
import { firstRows } from "./long";
import { LongText } from "./LongText";
import { ICON, type Sheet } from "./look";
import { moving } from "./motion";
import type { Failed } from "./store";
import { chat } from ".";

const REASONS = {
  key: "failedKey",
  missing: "failedMissing",
  busy: "failedBusy",
  unreachable: "failedUnreachable",
  unfinished: "failedUnfinished",
  no_agent: "failedNoAgent",
  other: "failedOther",
} as const satisfies Readonly<Record<Failure, keyof typeof words>>;

export function FailedCard({
  card,
  last,
  styles,
  scheme,
}: {
  readonly card: Failed;
  readonly last: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [open, setOpen] = useState(false);
  if (!last || card.tried === "yes") {
    return (
      <View testID="failed-line" style={styles.failedLine}>
        <Mark scheme={scheme} />
        <Text style={styles.failedLineText}>{words.noAnswer}</Text>
      </View>
    );
  }

  const retrying = card.tried === "sent";
  const fixedOnPc = card.failure === "key";

  function retry() {
    tick();
    chat.retry(card.id);
  }

  return (
    <Animated.View
      testID="failed"
      style={[styles.failed, card.fresh ? moving.entering : null]}
    >
      <View style={styles.failedHead}>
        <Mark scheme={scheme} />
        <Text style={styles.askTitle}>{words.noAnswer}</Text>
      </View>
      <Text style={styles.askValue}>
        {keptTogether(words[REASONS[card.failure]])}
      </Text>
      <View style={styles.failedFoot}>
        {retrying ? (
          <Animated.View
            testID="retrying"
            accessibilityRole="progressbar"
            accessibilityLabel={words.thinking}
            style={[styles.dots, moving.breathing]}
          >
            <View style={styles.dot} />
            <View style={styles.dot} />
            <View style={styles.dot} />
          </Animated.View>
        ) : fixedOnPc ? null : (
          <Pressable
            testID="retry"
            accessibilityRole="button"
            onPress={retry}
            style={styles.retryButton}
          >
            <Text style={styles.allowText}>{words.retry}</Text>
          </Pressable>
        )}
        {card.detail === "" ? null : (
          <Pressable
            testID="failed-details"
            accessibilityRole="button"
            accessibilityState={{ expanded: open }}
            onPress={() => setOpen(!open)}
            style={styles.details}
          >
            <Text style={styles.askNote}>{words.details}</Text>
            <Ionicons
              name={open ? "chevron-up" : "chevron-down"}
              size={ICON}
              color={palettes[scheme].muted}
            />
          </Pressable>
        )}
      </View>
      {open ? (
        <View testID="failed-detail" style={styles.failedDetail}>
          <Detail text={card.detail} styles={styles} scheme={scheme} />
        </View>
      ) : null}
    </Animated.View>
  );
}

function Detail({
  text,
  styles,
  scheme,
}: {
  readonly text: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const shown = firstRows(text);
  return shown === null ? (
    <Text selectable style={styles.outputText}>
      {text}
    </Text>
  ) : (
    <LongText
      title={words.details}
      text={text}
      shown={shown}
      look="outputText"
      styles={styles}
      scheme={scheme}
    />
  );
}

function Mark({ scheme }: { readonly scheme: Scheme }) {
  return (
    <Ionicons
      name="alert-circle-outline"
      size={ICON}
      color={palettes[scheme].danger}
    />
  );
}
