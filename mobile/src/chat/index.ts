import { Keyboard, Platform } from "react-native";
import { back } from "../back";
import { connection } from "../pc";
import { chatStore } from "./store";

const KEPT_TALKS = Platform.OS === "web" ? 3 : 0;

export const chat = chatStore(
  connection.link,
  undefined,
  undefined,
  back,
  () => Keyboard.dismiss(),
  undefined,
  KEPT_TALKS,
);
