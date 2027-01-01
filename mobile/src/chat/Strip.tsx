import { useIsFocused, useRouter } from "expo-router";
import { View } from "react-native";
import { find } from "../find";
import { FIND } from "../find/where";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { ICON, type Sheet } from "./look";

export function Strip({
  unread,
  expanded,
  styles,
  scheme,
  onOpenMenu,
}: {
  readonly unread: boolean;
  readonly expanded: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onOpenMenu: () => void;
}) {
  const router = useRouter();
  const front = useIsFocused();
  const palette = palettes[scheme];

  function toFind() {
    find.again();
    router.navigate(FIND);
  }

  if (!front) {
    return null;
  }
  return (
    <View style={styles.menuSpot}>
      <Press
        testID="menu"
        label={words.menu}
        state={{ expanded }}
        onPress={onOpenMenu}
        styles={styles}
        look="stripButton"
      >
        <Icon
          name="menu"
          size={ICON}
          color={unread ? palette.primary : palette.text}
        />
      </Press>
      <Press
        testID="find"
        label={words.findMessages}
        onPress={toFind}
        styles={styles}
        look="stripButton"
      >
        <Icon name="search" size={ICON} color={palette.text} />
      </Press>
    </View>
  );
}
