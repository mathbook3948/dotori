import { Stack } from "expo-router";
import { StyleSheet } from "react-native";
import { GestureHandlerRootView } from "react-native-gesture-handler";
import { KeyboardProvider } from "react-native-keyboard-controller";

export const settings = { initialRouteName: "index" } as const;

export function Shell() {
  return (
    <GestureHandlerRootView style={styles.root}>
      <KeyboardProvider>
        <Stack screenOptions={{ headerShown: false }}>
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
