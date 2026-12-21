import { BackHandler } from "react-native";
import { menuStore } from "./store";

export const menu = menuStore(BackHandler);
