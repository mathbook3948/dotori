import { Pressable, Text, View } from "react-native";
import { tick } from "../feel";
import { Character } from "../character/Character";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { HEAD, head, type Sheet } from "./look";

export function ChatHead({
  styles,
  scheme,
  onOpen,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onOpen: () => void;
}) {
  function opened() {
    tick();
    onOpen();
  }

  return (
    <View testID="head" style={styles.head}>
      <Pressable
        testID="avatar"
        accessibilityRole="button"
        accessibilityLabel={words.menu}
        onPress={opened}
      >
        <Character
          side={HEAD}
          ground={palettes[scheme].canvas}
          scheme={scheme}
          moving={head}
        />
      </Pressable>
      <View style={styles.name}>
        <Text style={styles.nameText}>{words.assistant}</Text>
      </View>
    </View>
  );
}
