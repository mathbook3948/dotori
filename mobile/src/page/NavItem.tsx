import { Text } from "react-native";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import { palettes, useScheme } from "../theme";
import { NAV_ICON } from "./formParts";
import type { Glyph } from "./glyphs";
import { Icon } from "./Icon";
import { Press } from "./Press";

export function NavItem({
  testID,
  icon,
  label,
  count = null,
  on = false,
  onPress,
}: {
  readonly testID: string;
  readonly icon: Glyph;
  readonly label: string;
  readonly count?: number | null;
  readonly on?: boolean;
  readonly onPress: () => void;
}) {
  const styles = useSheet();
  const palette = palettes[useScheme()];
  return (
    <Press
      testID={testID}
      state={{ selected: on }}
      onPress={onPress}
      styles={styles}
      look={on ? "navRowOn" : "navRow"}
    >
      <Icon
        name={icon}
        size={ICON_SMALL}
        wideSize={NAV_ICON}
        color={on ? palette.text : palette.muted}
      />
      <Text numberOfLines={1} style={on ? styles.navTextOn : styles.navText}>
        {label}
      </Text>
      {count === null ? null : <Text style={styles.navCount}>{count}</Text>}
    </Press>
  );
}
