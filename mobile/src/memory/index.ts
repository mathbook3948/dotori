import { sampledFact } from "../link";
import { connection } from "../pc";
import { memoryStore } from "./store";

export const memory = memoryStore(connection.link, sampledFact);
