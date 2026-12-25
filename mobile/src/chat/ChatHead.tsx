import { useSyncExternalStore, type ComponentRef, type RefObject } from "react";
import { Pressable, Text, View } from "react-native";
import { Character } from "../character/Character";
import { persona } from "../persona";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { Glass } from "./Glass";
import { HEAD, head, type Sheet } from "./look";

export function ChatHead({
  topicName,
  unread,
  styles,
  scheme,
  behind,
  onToggleTopics,
}: {
  readonly topicName: string | null;
  readonly unread: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
  readonly onToggleTopics: () => void;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);

  return (
    <View testID="head" style={styles.head} pointerEvents="box-none">
      <Pressable
        testID="topic-toggle"
        accessibilityRole="button"
        accessibilityLabel={words.switchTopic}
        onPress={onToggleTopics}
        style={styles.headPress}
      >
        <View style={styles.plateBox}>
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
          {unread ? (
            <View testID="topic-unread" style={styles.topicDot} />
          ) : null}
        </View>
        <Glass styles={styles} scheme={scheme} shape="name" behind={behind}>
          <View style={styles.nameRow}>
            <Text style={styles.nameText}>{look.name}</Text>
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
      </Pressable>
    </View>
  );
}
