import { Text } from "react-native";
import Animated from "react-native-reanimated";
import { useSheet } from "../chat/desk";
import { moving } from "../chat/motion";
import type { RunnerNote } from "../link/link";

export function RunnerNoted({
  testID,
  state,
}: {
  readonly testID: string;
  readonly state: RunnerNote | null;
}) {
  const styles = useSheet();
  if (state === null) {
    return (
      <Animated.View
        testID={`${testID}-reading`}
        style={[styles.tableReading, moving.breathing]}
      />
    );
  }
  const looks = {
    quiet: styles.formNote,
    warn: styles.tableWarn,
    danger: styles.formAlarm,
  };
  return (
    <Text testID={testID} numberOfLines={1} style={looks[state.tone]}>
      {state.text}
    </Text>
  );
}
