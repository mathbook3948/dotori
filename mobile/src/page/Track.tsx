import { Pressable, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { SettingsOption } from "../link/link";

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
  return (
    <View role="radiogroup" style={styles.track}>
      {options.map((option) => (
        <Pressable
          key={option.id}
          testID={`${id}-${option.id}`}
          role="radio"
          aria-checked={option.id === chosen}
          disabled={disabled}
          onPress={() => onChoose(option.id)}
          style={option.id === chosen ? styles.segmentOn : styles.segment}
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
