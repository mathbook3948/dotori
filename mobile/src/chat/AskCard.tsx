import { useState, type ReactNode } from "react";
import { Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { tick } from "../feel";
import type { AskRow } from "../link/link";
import { useWide } from "../room";
import type { Scheme } from "../theme";
import { filled, words } from "../words";
import { AskDesk } from "./AskDesk";
import { AskValue } from "./AskValue";
import { CameView } from "./CameView";
import { CardButton } from "./CardButton";
import { Fold } from "./Fold";
import { keptTogether } from "./keep";
import type { Sheet } from "./look";
import { moving } from "./motion";
import { OnPc } from "./OnPc";
import { foldsRecords, recordsOf } from "./records";
import type { Asking } from "./store";
import { chat } from ".";

const NONE: readonly AskRow[] = [];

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
  const wide = useWide();
  const [unfolded, setUnfolded] = useState(false);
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
      {wide ? (
        <AskDesk
          ask={ask}
          open={open}
          unfolded={unfolded}
          styles={styles}
          scheme={scheme}
        />
      ) : null}
      {(wide ? NONE : ask.rows).map((row) => (
        <View key={row.id} style={styles.askRow}>
          <Text style={styles.askLabel}>{row.label}</Text>
          <AskValue row={row} whole={open} styles={styles} scheme={scheme} />
        </View>
      ))}
      {ask.cut ? (
        <Text style={styles.askNote}>{keptTogether(words.cut)}</Text>
      ) : null}
      <Ending card={card} styles={styles} scheme={scheme}>
        {wide ? (
          <View style={styles.askSpace}>
            {foldsRecords(ask) ? (
              <Fold
                testID="ask-details"
                label={filled(words.relatedRecords, {
                  count: String(recordsOf(ask).length),
                })}
                open={unfolded}
                styles={styles}
                scheme={scheme}
                onPress={() => setUnfolded(!unfolded)}
              />
            ) : null}
          </View>
        ) : null}
      </Ending>
    </Animated.View>
  );
}

function Ending({
  card,
  styles,
  scheme,
  children,
}: {
  readonly card: Asking;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly children: ReactNode;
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
      {children}
      <CardButton
        testID="decline"
        label={words.decline}
        look="other"
        styles={styles}
        onPress={() => decide(false)}
      />
      <CardButton
        testID="allow"
        label={words.allow}
        look="main"
        styles={styles}
        onPress={() => decide(true)}
      />
    </View>
  );
}
