import { useState } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { Dots } from "../chat/Dots";
import { keptTogether } from "../chat/keep";
import { WideButtons, WideInput } from "../entries/WideForm";
import type { ConnectorItem, ConnectorLogin } from "../link/link";
import { CopyValue } from "../page/CopyValue";
import { HandBack } from "../page/HandBack";
import { Press } from "../page/Press";
import { Spinner } from "../page/Spinner";
import { words } from "../words";
import { connectors } from ".";

const CANCEL = { kind: "cancel" } as const;

export function FormLogin({
  login,
  onCard = false,
}: {
  readonly login: ConnectorLogin;
  readonly onCard?: boolean;
}) {
  return (
    <>
      <SignInPage login={login} />
      <Signing login={login} onCard={onCard} />
      <WayBack login={login} />
    </>
  );
}

function Signing({
  login,
  onCard = false,
}: {
  readonly login: ConnectorLogin;
  readonly onCard?: boolean;
}) {
  const styles = useSheet();
  return (
    <View testID="connector-signing" style={styles.runnerLine}>
      <View style={styles.signingSaid}>
        {onCard ? <Dots styles={styles} /> : <Spinner />}
        <Text
          style={[styles.runnerSaid, login.alarm ? styles.formAlarm : null]}
        >
          {keptTogether(login.said)}
        </Text>
      </View>
      <Press
        testID="connector-signing-cancel"
        onPress={() => connectors.login(CANCEL)}
        styles={styles}
        look="runnerText"
      >
        <Text style={styles.formNote}>{words.cancel}</Text>
      </Press>
    </View>
  );
}

function SignInPage({ login }: { readonly login: ConnectorLogin }) {
  return login.url === "" ? null : (
    <CopyValue
      testID="connector-url"
      text={login.url}
      shown={login.shown}
      opens
    />
  );
}

function WayBack({ login }: { readonly login: ConnectorLogin }) {
  const styles = useSheet();
  return login.url === "" ? null : (
    <View style={styles.runnerSteps}>
      <HandBack
        id="connector-back"
        help={words.connectorBackHelp}
        hint={words.connectorBackHint}
        onHand={(address) => connectors.login({ kind: "back", address })}
      />
    </View>
  );
}

export function RowLogin({
  item,
  login,
  away,
}: {
  readonly item: Extract<ConnectorItem, { readonly kind: "mcp" }>;
  readonly login: ConnectorLogin | null;
  readonly away: boolean;
}) {
  const styles = useSheet();
  const status = item.status;
  if (login?.going === true) {
    return (
      <View style={styles.runnerSteps}>
        <Signing login={login} />
        <SignInPage login={login} />
        <WayBack login={login} />
      </View>
    );
  }
  return (
    <View style={styles.runnerSteps}>
      {status === null || login?.asksClient === true ? null : (
        <View style={styles.runnerLine}>
          <Text
            testID={`connector-status-${item.id}`}
            style={[
              styles.runnerSaid,
              status.tone === "warn" ? styles.tableWarn : styles.formAlarm,
            ]}
          >
            {keptTogether(status.text)}
          </Text>
          {status.needsLogin ? (
            <Press
              testID={`connector-login-${item.name}`}
              disabled={away}
              onPress={() => start(item.name, "", "")}
              styles={styles}
              look="runnerText"
            >
              <Text style={styles.formNote}>{words.connectorLogin}</Text>
            </Press>
          ) : null}
        </View>
      )}
      {login === null ? null : (
        <Text
          testID="connector-login-said"
          style={login.alarm ? styles.formAlarm : styles.formNote}
        >
          {keptTogether(login.said)}
        </Text>
      )}
      {login?.asksClient === true ? (
        <OwnClient name={item.name} away={away} />
      ) : null}
    </View>
  );
}

function start(name: string, clientId: string, clientSecret: string) {
  connectors.login({ kind: "start", name, clientId, clientSecret });
}

function OwnClient({
  name,
  away,
}: {
  readonly name: string;
  readonly away: boolean;
}) {
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  return (
    <>
      <WideInput
        testID="connector-own-client-id"
        label={words.connectorClientId}
        value={id}
        placeholder={words.connectorClientId}
        disabled={away}
        onChangeText={setId}
      />
      <WideInput
        testID="connector-own-client-secret"
        label={words.connectorClientSecret}
        value={secret}
        placeholder={words.optional}
        secureTextEntry
        disabled={away}
        onChangeText={setSecret}
      />
      <WideButtons
        testID="connector-own-client-login"
        label={words.connectorLogin}
        disabled={away || id.trim() === ""}
        onPress={() => start(name, id, secret)}
        onCancel={() => connectors.login(CANCEL)}
      />
    </>
  );
}
