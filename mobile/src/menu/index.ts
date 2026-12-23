import { BackHandler } from "react-native";
import { sampledPlaces } from "../link";
import { menuStore } from "./store";

export const menu = menuStore(BackHandler, sampledPlaces);
