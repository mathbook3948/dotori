import { Text, View } from "react-native";
import { Icon } from "../page/Icon";
import { palettes, type Scheme } from "../theme";
import { FILE_MARK } from "./fileParts";
import type { Sheet } from "./look";

export function FileCard({
  name,
  kind,
  styles,
  scheme,
}: {
  readonly name: string;
  readonly kind: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View style={styles.fileCard}>
      <Icon
        name="document-outline"
        size={FILE_MARK}
        wideSize={FILE_MARK}
        color={palettes[scheme].muted}
      />
      <View style={styles.fileCardSaid}>
        <Text numberOfLines={1} style={styles.sentFileName}>
          {name}
        </Text>
        <Text numberOfLines={1} style={styles.sentFileKind}>
          {kind}
        </Text>
      </View>
    </View>
  );
}
