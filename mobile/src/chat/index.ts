import { BackHandler } from "react-native";
import { connection } from "../pc";
import { chatStore } from "./store";

export const chat = chatStore(
  connection.link,
  undefined,
  undefined,
  BackHandler,
);
