import { connection } from "../pc";
import { vaultStore } from "./store";

export const vault = vaultStore(connection.link);
