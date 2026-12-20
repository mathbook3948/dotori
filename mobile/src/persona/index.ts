import { connection } from "../pc";
import { personaStore } from "./store";

export const persona = personaStore(connection.link);
