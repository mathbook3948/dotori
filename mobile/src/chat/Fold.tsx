import { Text } from "react-native";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { palettes, type Scheme } from "../theme";
import { FOLD_CHEVRON } from "./askParts";
import type { Sheet } from "./look";

export function Fold({
  testID,
  label,
  open,
  styles,
  scheme,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly open: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onPress: () => void;
}) {
  return (
    <Press
      testID={testID}
      state={{ expanded: open }}
      onPress={onPress}
      styles={styles}
      look="foldButton"
      over="overRow"
    >
      <Text style={styles.askNote}>{label}</Text>
      <Icon
        name={open ? "chevron-up" : "chevron-down"}
        size={FOLD_CHEVRON}
        wideSize={FOLD_CHEVRON}
        color={palettes[scheme].muted}
      />
    </Press>
  );
}
