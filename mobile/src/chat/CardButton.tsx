import { Text } from "react-native";
import { Press } from "../page/Press";
import type { Sheet } from "./look";

const LOOKS = {
  main: { button: "allowButton", text: "allowText", over: "overMain" },
  other: { button: "declineButton", text: "declineText", over: "over" },
  later: { button: "laterButton", text: "laterText", over: "over" },
  retry: { button: "retryButton", text: "allowText", over: "overMain" },
  settings: { button: "quietButton", text: "declineText", over: "overRow" },
} as const;

export function CardButton({
  testID,
  label,
  look,
  styles,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly look: keyof typeof LOOKS;
  readonly styles: Sheet;
  readonly onPress: () => void;
}) {
  const { button, text, over } = LOOKS[look];
  return (
    <Press
      testID={testID}
      onPress={onPress}
      styles={styles}
      look={button}
      over={over}
    >
      <Text style={styles[text]}>{label}</Text>
    </Press>
  );
}
