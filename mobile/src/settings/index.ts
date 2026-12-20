import { connection } from "../pc";
import { settingsStore } from "./store";

export const settings = settingsStore(connection.link);
