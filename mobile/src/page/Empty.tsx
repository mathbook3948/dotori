import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { palettes, useScheme } from "../theme";
import type { Glyph } from "./glyphs";
import { Icon } from "./Icon";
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
  readonly icon: Glyph;
  readonly title: string;
  readonly hint: string;
  readonly children?: ReactNode;
}) {
  const scheme = useScheme();
  const styles = useSheet();
  return (
    <View testID={testID} style={styles.emptyPart}>
      <Icon
        name={icon}
        size={EMPTY_ICON}
        wideSize={EMPTY_ICON}
        color={palettes[scheme].muted}
      />
      <Text style={styles.emptyTitle}>{keptTogether(title)}</Text>
      {hint === "" ? null : (
        <Text style={styles.emptyHint}>{keptTogether(hint)}</Text>
      )}
      {children}
    </View>
  );
}
