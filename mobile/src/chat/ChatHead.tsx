import { useSyncExternalStore, type ComponentRef, type RefObject } from "react";
import { Text, View } from "react-native";
import { Character } from "../character/Character";
import { persona } from "../persona";
import { palettes, type Scheme } from "../theme";
import { Glass } from "./Glass";
import { HEAD, head, type Sheet } from "./look";

export function ChatHead({
  topicName,
  styles,
  scheme,
  behind,
}: {
  readonly topicName: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  return (
    <View testID="head" style={styles.head} pointerEvents="none">
      <Glass
        styles={styles}
        scheme={scheme}
        shape="plate"
        behind={behind}
        testID="plate"
      >
        <Character
          side={HEAD}
          ground={palettes[scheme].canvas}
          scheme={scheme}
          moving={head}
        />
      </Glass>
      <Glass styles={styles} scheme={scheme} shape="name" behind={behind}>
        <View style={styles.nameRow}>
          <Text style={styles.nameText} numberOfLines={1}>
            {look.name}
          </Text>
          {topicName === null ? null : (
            <Text
              testID="topic-name"
              style={styles.topicNameText}
              numberOfLines={1}
            >
              {topicName}
            </Text>
          )}
        </View>
      </Glass>
    </View>
  );
}
