import { Linking } from "react-native";
import { connection } from "../pc";
import { connectorsStore } from "./store";

export const connectors = connectorsStore(connection.link, (url) => {
  void Linking.openURL(url);
});
