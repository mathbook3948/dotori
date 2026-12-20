import { Ionicons } from "@expo/vector-icons";
import { Pressable, Text, View } from "react-native";
import { drawer } from "../drawer";
import { tick } from "../feel";
import { Character } from "../character/Character";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { HEAD, ICON, head, type Sheet } from "./look";

export function ChatHead({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  function opened() {
    tick();
    drawer.open();
  }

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
      <Pressable
        testID="menu"
        accessibilityRole="button"
        accessibilityLabel={words.menu}
        onPress={opened}
        style={styles.menuButton}
      >
        <Ionicons name="menu" size={ICON} color={palettes[scheme].text} />
      </Pressable>
    </View>
  );
}
