import { Image, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { moving } from "../chat/motion";
import type { SiteIcon } from "../link/link";
import { useScheme } from "../theme";
import { initialOf } from "./filter";
import { entrySheets } from "./look";

export type MarkOf = "vault" | "connector";

export function Mark({
  of,
  label,
  icon,
}: {
  readonly of: MarkOf;
  readonly label: string;
  readonly icon: SiteIcon | null;
}) {
  const styles = entrySheets[useScheme()];
  if (icon?.reading === true) {
    return (
      <Animated.View
        testID={`${of}-mark-reading`}
        style={[styles.mark, moving.breathing]}
      />
    );
  }
  const picture = icon?.picture ?? null;
  return (
    <View style={styles.mark}>
      {picture === null ? (
        <Text style={styles.markLetter}>{initialOf(label)}</Text>
      ) : (
        <Image
          testID={`${of}-mark-picture`}
          source={{ uri: `data:image/png;base64,${picture}` }}
          style={styles.markPicture}
        />
      )}
    </View>
  );
}
