import { useRouter } from "expo-router";
import { Pressable, Text } from "react-native";
import { keptTogether } from "../chat/keep";
import type { Sheet } from "../chat/look";
import { tick } from "../feel";
import type { FactRow } from "../link/link";
import { FACT } from "./where";
import { memory } from ".";

export function Fact({
  row,
  styles,
}: {
  readonly row: FactRow;
  readonly styles: Sheet;
}) {
  const router = useRouter();

  function opened() {
    tick();
    memory.open(row.id);
    router.navigate({ pathname: FACT, params: { id: row.id } });
  }

  return (
    <Pressable
      testID={`fact-${row.id}`}
      accessibilityRole="button"
      onPress={opened}
      style={styles.memoryRow}
    >
      <Text style={styles.memoryText}>{keptTogether(row.text)}</Text>
      {row.subject === "" ? null : (
        <Text numberOfLines={1} style={styles.memoryDay}>
          {row.subject}
        </Text>
      )}
    </Pressable>
  );
}
