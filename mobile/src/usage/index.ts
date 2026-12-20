import { connection } from "../pc";
import { usageStore } from "./store";

export const usage = usageStore(connection.link);
