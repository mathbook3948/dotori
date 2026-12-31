import { Image, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { ICON_SMALL, type Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { initialOf } from "../entries/filter";
import type { SiteIcon } from "../link/link";
import { Icon } from "../page/Icon";
import { palettes, type Scheme } from "../theme";

export function SiteMark({
  site,
  icon,
  styles,
  scheme,
}: {
  readonly site: string | null;
  readonly icon: SiteIcon | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (site === null) {
    return (
      <View style={styles.routineMark}>
        <Icon
          name="book-outline"
          size={ICON_SMALL + 2}
          color={palettes[scheme].text}
        />
      </View>
    );
  }
  if (icon?.reading === true) {
    return (
      <Animated.View
        testID="site-mark-reading"
        style={[styles.routineMark, moving.breathing]}
      />
    );
  }
  const picture = icon?.picture ?? null;
  return (
    <View style={styles.routineMark}>
      {picture === null ? (
        <Text style={styles.markLetter}>{initialOf(site)}</Text>
      ) : (
        <Image
          testID="site-mark-picture"
          source={{ uri: `data:image/png;base64,${picture}` }}
          style={styles.markPicture}
        />
      )}
    </View>
  );
}
