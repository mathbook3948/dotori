import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import type { RunnerLogin } from "../link/link";
import { CopyValue } from "../page/CopyValue";
import { HandBack } from "../page/HandBack";
import { Press } from "../page/Press";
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
        <CopyValue
          testID="runner-url"
          text={login.url}
          shown={login.shown}
          opens
        />
      )}
      {login.code === "" ? null : (
        <View style={styles.runnerLine}>
          <Text style={styles.formNote}>{words.runnerCodeEnter}</Text>
          <View style={styles.formField}>
            <CopyValue
              testID="runner-code"
              text={login.code}
              shown={login.code}
              coded
            />
          </View>
        </View>
      )}
      {login.takesCode && login.url !== "" ? (
        <HandBack
          id="runner-code"
          help={words.runnerCodeHelp}
          hint={words.runnerCodeHint}
          onHand={onCode}
        />
      ) : null}
    </View>
  );
}
