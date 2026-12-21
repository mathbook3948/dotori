import { useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { Character } from "../character/Character";
import { persona } from "../persona";
import { palettes, type Scheme } from "../theme";
import { HEAD, head, type Sheet } from "./look";

export function ChatHead({
  styles,
  scheme,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  return (
    <View testID="head" style={styles.head} pointerEvents="none">
      <Character
        side={HEAD}
        ground={palettes[scheme].canvas}
        scheme={scheme}
        moving={head}
      />
      <View style={styles.name}>
        <Text style={styles.nameText}>{look.name}</Text>
      </View>
    </View>
  );
}
