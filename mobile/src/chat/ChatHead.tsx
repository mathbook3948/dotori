import { Text, View } from "react-native";
import { Character } from "../character/Character";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { HEAD, head, type Sheet } from "./look";

export function ChatHead({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View testID="head" style={styles.head}>
      <Character
        side={HEAD}
        ground={palettes[scheme].canvas}
        scheme={scheme}
        moving={head}
      />
      <View style={styles.name}>
        <Text style={styles.nameText}>{words.assistant}</Text>
      </View>
    </View>
  );
}
