import { Keyboard } from "react-native";
import { back } from "../back";
import { connection } from "../pc";
import { chatStore } from "./store";

export const chat = chatStore(connection.link, undefined, undefined, back, () =>
  Keyboard.dismiss(),
);
