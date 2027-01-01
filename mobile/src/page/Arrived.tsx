import type { ReactNode } from "react";
import { useSyncExternalStore } from "react";
import { View } from "react-native";
import Animated from "react-native-reanimated";
import { moving } from "../chat/motion";
import { connection } from "../pc";
import { useWide } from "../room";
import { useScheme } from "../theme";
import { words } from "../words";
import { arrival } from "./arrival";
import { EmptyCard } from "./Empty";
import { pageSheets, type PageSheet } from "./look";

const WAITING_ROWS = [{ id: "first" }, { id: "second" }, { id: "third" }];

export function Arrived<T>({
  value,
  render,
}: {
  readonly value: T | null;
  readonly render: (value: T, away: boolean) => ReactNode;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const { phase } = useSyncExternalStore(
    connection.subscribe,
    connection.snapshot,
  );
  const arrived = arrival(value, phase);
  if (arrived.kind === "here") {
    return render(arrived.value, arrived.away);
  }
  if (arrived.kind === "away") {
    return <EmptyCard testID="page-away" said={words.pcAway} />;
  }
  return <Waiting styles={styles} />;
}

function Waiting({ styles }: { readonly styles: PageSheet }) {
  return (
    <Animated.View
      testID="page-waiting"
      accessibilityRole="progressbar"
      style={[styles.body, useWide() ? moving.waited : null]}
    >
      <View style={styles.group}>
        {WAITING_ROWS.map((bar) => (
          <View key={bar.id} style={styles.bars}>
            <View style={styles.barLabel} />
            <View style={styles.barValue} />
          </View>
        ))}
      </View>
    </Animated.View>
  );
}
