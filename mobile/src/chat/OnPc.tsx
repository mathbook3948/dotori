import { Text } from "react-native";
import type { Sheet } from "./look";

export function OnPc({
  testID,
  pc,
  styles,
}: {
  readonly testID: string;
  readonly pc: string | null | undefined;
  readonly styles: Sheet;
}) {
  return pc === null || pc === undefined ? null : (
    <Text testID={testID} style={styles.onPc}>{`  ${pc}`}</Text>
  );
}
