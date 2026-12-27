import { Stack } from "expo-router";
import { useSyncExternalStore } from "react";
import { StyleSheet } from "react-native";
import { GestureHandlerRootView } from "react-native-gesture-handler";
import { KeyboardProvider } from "react-native-keyboard-controller";
import { browser } from "./browser";
import { connectors } from "./connectors";
import { notices } from "./notices";
import { persona } from "./persona";
import { speech } from "./speech";
import { vault } from "./vault";

const browserHeld = {
  focus: () => browser.hold(true),
  blur: () => browser.hold(false),
};

const vaultFocused = {
  focus: () => vault.refresh(),
};

const vaultItemLeft = {
  blur: () => vault.cancelPending(),
};

const connectorsFocused = {
  focus: () => connectors.refresh(),
};

const connectorEditLeft = {
  blur: () => connectors.cancelPending(),
};

const chatSeen = {
  focus: () => {
    browser.hold(false);
    notices.onChat(true);
  },
  blur: () => notices.onChat(false),
};

export function Shell() {
  useSyncExternalStore(notices.subscribe, notices.snapshot);
  useSyncExternalStore(persona.subscribe, persona.snapshot);
  const voice = useSyncExternalStore(speech.subscribe, speech.snapshot);
  return (
    <GestureHandlerRootView key={voice.id} style={styles.root}>
      <KeyboardProvider>
        <Stack screenOptions={{ headerShown: false }}>
          <Stack.Screen name="index" listeners={chatSeen} />
          <Stack.Screen name="fact" dangerouslySingular={eachFact} />
          <Stack.Screen name="browser" listeners={browserHeld} />
          <Stack.Screen name="vault" listeners={vaultFocused} />
          <Stack.Screen name="vault-item" listeners={vaultItemLeft} />
          <Stack.Screen name="connectors" listeners={connectorsFocused} />
          <Stack.Screen name="connector-item" listeners={connectorEditLeft} />
          <Stack.Screen name="connector-form" listeners={connectorEditLeft} />
        </Stack>
      </KeyboardProvider>
    </GestureHandlerRootView>
  );
}

function eachFact(name: string, params: Record<string, unknown>): string {
  const id = params["id"];
  return typeof id === "string" ? `${name}:${id}` : name;
}

const styles = StyleSheet.create({ root: { flex: 1 } });
