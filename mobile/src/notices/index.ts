import { router } from "expo-router";
import { AppState } from "react-native";
import { connection } from "../pc";
import { noticesStore } from "./store";

export const notices = noticesStore(connection.link, {
  shelf: { show: () => {}, take: () => {}, takeAll: () => {} },
  seat: () => Promise.resolve(null),
  stays: () => false,
  appState: AppState,
  tapped: () => ({ remove: () => {} }),
  openChat: () => router.navigate("/"),
  paired: { subscribe: () => () => {}, snapshot: () => true },
  leave: () => {},
});
