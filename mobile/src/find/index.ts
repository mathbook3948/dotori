import { connection } from "../pc";
import { findStore } from "./store";

export const find = findStore(connection.link);
