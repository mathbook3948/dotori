import { Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { sheets } from "../chat/look";
import type { Hinted } from "../link/link";
import { useScheme } from "../theme";

function Wrong({
  testID,
  title,
  hint = null,
}: {
  readonly testID: string;
  readonly title: string;
  readonly hint?: string | null;
}) {
  const styles = sheets[useScheme()];
  return (
    <View testID={testID} style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(title)}</Text>
      {hint === null ? null : (
        <Text style={styles.pageWrongHint}>{keptTogether(hint)}</Text>
      )}
    </View>
  );
}

export function Failed({
  testID,
  failed,
}: {
  readonly testID: string;
  readonly failed: string | null;
}) {
  return failed === null ? null : <Wrong testID={testID} title={failed} />;
}

export function WrongFoot({
  broken,
  brokenID,
  failed,
  failedID,
}: {
  readonly broken: readonly Hinted[];
  readonly brokenID: string;
  readonly failed: string | null;
  readonly failedID: string;
}) {
  const styles = sheets[useScheme()];
  return (
    <View style={styles.pageFoot}>
      {broken.map((entry) => (
        <Wrong
          key={entry.id}
          testID={brokenID}
          title={entry.title}
          hint={entry.hint}
        />
      ))}
      <Failed testID={failedID} failed={failed} />
    </View>
  );
}
