import { useSyncExternalStore } from "react";
import { Text } from "react-native";
import { connectors } from "../connectors";
import { FormLogin } from "../connectors/LoginBox";
import { cardItem } from "../connectors/where";
import { FormButtons } from "./FormButtons";
import { keptTogether } from "./keep";
import type { Sheet } from "./look";
import type { Filling } from "./store";

export function CardSignIn({
  card,
  styles,
  onLater,
}: {
  readonly card: Filling;
  readonly styles: Sheet;
  readonly onLater: () => void;
}) {
  const { list } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const { form } = card;
  const login = list?.login?.item === cardItem(form.id) ? list.login : null;
  if (login?.going === true) {
    return <FormLogin login={login} onCard />;
  }
  return (
    <>
      {login === null ? null : (
        <Text testID="form-login-said" style={styles.formAlarm}>
          {keptTogether(login.said)}
        </Text>
      )}
      <FormButtons
        form={form}
        styles={styles}
        onLater={onLater}
        onKeep={() => connectors.login({ kind: "card", id: form.id })}
      />
    </>
  );
}
