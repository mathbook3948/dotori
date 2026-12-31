import { useState } from "react";
import { Text, TextInput, View } from "react-native";
import { useSheet } from "../chat/desk";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { Press } from "./Press";

export function HandBack({
  id,
  help,
  hint,
  onHand,
}: {
  readonly id: string;
  readonly help: string;
  readonly hint: string;
  readonly onHand: (typed: string) => void;
}) {
  const styles = useSheet();
  const [typed, setTyped] = useState("");

  function enter() {
    if (typed.trim() !== "") {
      onHand(typed);
      setTyped("");
    }
  }

  return (
    <>
      <Text style={styles.formNote}>{help}</Text>
      <View style={styles.runnerLine}>
        <View style={[styles.field, styles.formField]}>
          <TextInput
            testID={`${id}-input`}
            accessibilityLabel={hint}
            value={typed}
            onChangeText={setTyped}
            onSubmitEditing={enter}
            placeholder={hint}
            placeholderTextColor={palettes[useScheme()].muted}
            autoCapitalize="none"
            autoCorrect={false}
            style={styles.fieldInput}
          />
        </View>
        <Press
          testID={`${id}-enter`}
          onPress={enter}
          styles={styles}
          look="runnerEnter"
        >
          <Text style={styles.runnerEnterText}>{words.runnerContinue}</Text>
        </Press>
      </View>
    </>
  );
}
