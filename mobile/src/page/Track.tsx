import { Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { useSheet } from "../chat/desk";
import { moving } from "../chat/motion";
import type { SettingsOption } from "../link/link";
import { placed } from "../theme";
import { boldWidth } from "./drawnWidth";
import { TRACK_ROOM } from "./formParts";
import { laidOut } from "./laidOut";

export function Track({
  id,
  chosen,
  disabled,
  onChoose,
  options,
}: {
  readonly id: string;
  readonly chosen: string;
  readonly disabled: boolean;
  readonly onChoose: (id: string) => void;
  readonly options: readonly SettingsOption[];
}) {
  const styles = useSheet();
  const choices = laidOut(options, boldWidth);
  const now = choices.find((option) => option.id === chosen);
  return (
    <View role="radiogroup" style={styles.track}>
      {now === undefined ? null : (
        <Animated.View
          style={[
            styles.trackThumb,
            moving.thumb,
            placed({ left: TRACK_ROOM + now.left, width: now.width }),
          ]}
        />
      )}
      {choices.map((option) => (
        <Pressable
          key={option.id}
          testID={`${id}-${option.id}`}
          role="radio"
          aria-checked={option.id === chosen}
          disabled={disabled}
          onPress={() => onChoose(option.id)}
          style={[styles.choice, placed({ width: option.width })]}
        >
          <Text
            numberOfLines={1}
            style={
              option.id === chosen ? styles.segmentTextOn : styles.segmentText
            }
          >
            {option.label}
          </Text>
        </Pressable>
      ))}
    </View>
  );
}
