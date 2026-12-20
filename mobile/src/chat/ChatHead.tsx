import { useRef, type ComponentRef } from "react";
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
  readonly onOpen: (under: number) => void;
}) {
  const shown = useRef<ComponentRef<typeof View>>(null);

  function opened() {
    tick();
    shown.current?.measureInWindow((_x, y, _width, height) => {
      onOpen(y + height);
    });
  }

  return (
    <View ref={shown} testID="head" style={styles.head}>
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
