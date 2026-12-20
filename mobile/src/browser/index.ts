import { AppState } from "react-native";
import { connection } from "../pc";
import { browserStore } from "./store";

export const browser = browserStore(connection.link, AppState);
