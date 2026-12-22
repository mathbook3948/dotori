import { Ionicons } from "@expo/vector-icons";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { palettes, useScheme } from "../theme";
import { EMPTY_ICON, pageSheets } from "./look";

export function EmptyCard({
  testID,
  said,
}: {
  readonly testID: string;
  readonly said: string;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <View testID={testID} style={styles.emptyCard}>
      <Text style={styles.emptyText}>{keptTogether(said)}</Text>
    </View>
  );
}

export function EmptyPart({
  testID,
  icon,
  title,
  hint,
  children,
}: {
  readonly testID: string;
  readonly icon: keyof typeof Ionicons.glyphMap;
  readonly title: string;
  readonly hint: string;
  readonly children?: ReactNode;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  return (
    <View testID={testID} style={styles.emptyPart}>
      <Ionicons name={icon} size={EMPTY_ICON} color={palettes[scheme].muted} />
      <Text style={styles.emptyText}>{keptTogether(title)}</Text>
      {hint === "" ? null : (
        <Text style={styles.emptyText}>{keptTogether(hint)}</Text>
      )}
      {children}
    </View>
  );
}
