import { Text, View } from "react-native";
import { keptTogether } from "./keep";
import type { Sheet } from "./look";

export function JobSaid({
  testID,
  said,
  took,
  failed,
  styles,
}: {
  readonly testID: string;
  readonly said: string;
  readonly took: string | null;
  readonly failed: boolean;
  readonly styles: Sheet;
}) {
  if (failed) {
    return (
      <Text testID={testID} numberOfLines={2} style={styles.jobFailed}>
        {keptTogether(took === null ? said : `${said} (${took})`)}
      </Text>
    );
  }
  return (
    <View testID={testID} style={styles.jobSaidLine}>
      <View style={styles.jobSaidWords}>
        <Text numberOfLines={1} style={styles.jobSaid}>
          {keptTogether(said)}
        </Text>
      </View>
      {took === null ? null : <Text style={styles.jobSaid}>{`(${took})`}</Text>}
    </View>
  );
}
