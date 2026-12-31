import { setStringAsync } from "expo-clipboard";
import { useState } from "react";
import { Linking, Text, TextInput, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { RunnerLogin } from "../link/link";
import { PaneButton } from "../page/Pane";
import { Press } from "../page/Press";
import { palettes, useScheme } from "../theme";
import { words } from "../words";

export function RunnerLoginBox({
  login,
  onCode,
  onCancel,
}: {
  readonly login: RunnerLogin;
  readonly onCode: (code: string) => void;
  readonly onCancel: () => void;
}) {
  const styles = useSheet();
  return (
    <View testID="runner-login" style={styles.runnerLogin}>
      <View style={styles.runnerLine}>
        <Text style={styles.runnerSaid}>{login.said}</Text>
        <Press
          testID="runner-login-cancel"
          onPress={onCancel}
          styles={styles}
          look="runnerText"
        >
          <Text style={styles.formNote}>{words.cancel}</Text>
        </Press>
      </View>
      {login.url === "" ? null : (
        <Value testID="runner-url" text={login.url} shown={login.shown} opens />
      )}
      {login.code === "" ? null : (
        <View style={styles.runnerLine}>
          <Text style={styles.formNote}>{words.runnerCodeEnter}</Text>
          <View style={styles.formField}>
            <Value testID="runner-code" text={login.code} shown={login.code} />
          </View>
        </View>
      )}
      {login.takesCode && login.url !== "" ? <Code onCode={onCode} /> : null}
    </View>
  );
}

function Value({
  testID,
  text,
  shown,
  opens = false,
}: {
  readonly testID: string;
  readonly text: string;
  readonly shown: string;
  readonly opens?: boolean;
}) {
  const styles = useSheet();
  const [copied, setCopied] = useState(false);
  return (
    <View style={styles.runnerValue}>
      <Text
        testID={testID}
        numberOfLines={1}
        selectable
        style={opens ? styles.runnerValueText : styles.runnerValueCode}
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

function Code({ onCode }: { readonly onCode: (code: string) => void }) {
  const styles = useSheet();
  const [code, setCode] = useState("");

  function enter() {
    if (code.trim() !== "") {
      onCode(code);
      setCode("");
    }
  }

  return (
    <>
      <Text style={styles.formNote}>{words.runnerCodeHelp}</Text>
      <View style={styles.runnerLine}>
        <View style={[styles.field, styles.formField]}>
          <TextInput
            testID="runner-code-input"
            accessibilityLabel={words.runnerCodeHint}
            value={code}
            onChangeText={setCode}
            onSubmitEditing={enter}
            placeholder={words.runnerCodeHint}
            placeholderTextColor={palettes[useScheme()].muted}
            autoCapitalize="none"
            autoCorrect={false}
            style={styles.fieldInput}
          />
        </View>
        <Press
          testID="runner-code-enter"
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
