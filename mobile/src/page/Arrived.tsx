import { Ionicons } from "@expo/vector-icons";
import type { ReactNode } from "react";
import { useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { connection } from "../pc";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { arrival } from "./arrival";
import { STATE_ICON, pageSheets, type PageSheet } from "./look";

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
    return (
      <Said
        testID="page-away"
        icon="cloud-offline-outline"
        words={words.pcAway}
      />
    );
  }
  return <Waiting styles={styles} />;
}

function Waiting({ styles }: { readonly styles: PageSheet }) {
  return (
    <View
      testID="page-waiting"
      accessibilityRole="progressbar"
      style={styles.body}
    >
      <View style={styles.group}>
        {WAITING_ROWS.map((bar) => (
          <View key={bar.id} style={styles.bars}>
            <View style={styles.barLabel} />
            <View style={styles.barValue} />
          </View>
        ))}
      </View>
    </View>
  );
}

export function Said({
  testID,
  icon,
  words: said,
}: {
  readonly testID: string;
  readonly icon: keyof typeof Ionicons.glyphMap;
  readonly words: string;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  return (
    <View testID={testID} style={styles.state}>
      <Ionicons name={icon} size={STATE_ICON} color={palettes[scheme].muted} />
      <Text style={styles.stateText}>{keptTogether(said)}</Text>
    </View>
  );
}
