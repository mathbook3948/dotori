import { Image, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { moving } from "../chat/motion";
import type { SiteIcon } from "../link/link";
import { initialOf } from "./filter";
import type { ConnectorSheet } from "./look";

export function ConnectorMark({
  label,
  icon,
  styles,
}: {
  readonly label: string;
  readonly icon: SiteIcon | null;
  readonly styles: ConnectorSheet;
}) {
  if (icon?.reading === true) {
    return (
      <Animated.View
        testID="connector-mark-reading"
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
          testID="connector-mark-picture"
          source={{ uri: `data:image/png;base64,${picture}` }}
          style={styles.markPicture}
        />
      )}
    </View>
  );
}
