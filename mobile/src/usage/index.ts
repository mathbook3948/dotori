import { connection } from "../pc";
import { usageStore } from "./store";

export const usage = usageStore(connection.link);

export const lastMonth = usageStore(connection.link, "month");
