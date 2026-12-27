import { connection } from "../pc";
import { connectorsStore } from "./store";

export const connectors = connectorsStore(connection.link);
