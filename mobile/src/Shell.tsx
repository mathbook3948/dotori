import { Stack } from "expo-router";
import { useSyncExternalStore } from "react";
import { StyleSheet } from "react-native";
import { GestureHandlerRootView } from "react-native-gesture-handler";
import { KeyboardProvider } from "react-native-keyboard-controller";
import { notices } from "./notices";

export const settings = { initialRouteName: "index" } as const;

const chatSeen = {
  focus: () => notices.onChat(true),
  blur: () => notices.onChat(false),
};

export function Shell() {
  useSyncExternalStore(notices.subscribe, notices.snapshot);
  return (
    <GestureHandlerRootView style={styles.root}>
      <KeyboardProvider>
        <Stack screenOptions={{ headerShown: false }}>
          <Stack.Screen name="index" listeners={chatSeen} />
          <Stack.Screen name="fact" dangerouslySingular={eachFact} />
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
