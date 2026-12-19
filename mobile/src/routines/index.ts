import { connection } from "../pc";
import { routinesStore } from "./store";

export const routines = routinesStore(connection.link);
