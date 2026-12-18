import { connection } from "../pc";
import { chatStore } from "./store";

export const chat = chatStore(connection.link);
