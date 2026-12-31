import { setStringAsync } from "expo-clipboard";
import { useState } from "react";
import { Linking, Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { words } from "../words";
import { PaneButton } from "./Pane";

export function CopyValue({
  testID,
  text,
  shown,
  opens = false,
  coded = false,
}: {
  readonly testID: string;
  readonly text: string;
  readonly shown: string;
  readonly opens?: boolean;
  readonly coded?: boolean;
}) {
  const styles = useSheet();
  const [copied, setCopied] = useState(false);
  return (
    <View style={styles.runnerValue}>
      <Text
        testID={testID}
        numberOfLines={1}
        selectable
        style={coded ? styles.runnerValueCode : styles.runnerValueText}
      >
        {shown}
      </Text>
      <PaneButton
        testID={`${testID}-copy`}
        label={words.copy}
        icon={copied ? "checkmark" : "copy-outline"}
        onPress={() => {
          void setStringAsync(text).then(() => setCopied(true));
        }}
      />
      {opens ? (
        <PaneButton
          testID={`${testID}-open`}
          label={words.openIt}
          icon="open-outline"
          onPress={() => {
            void Linking.openURL(text);
          }}
        />
      ) : null}
    </View>
  );
}
