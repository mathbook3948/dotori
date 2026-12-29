import { chat } from "../chat";
import { connection } from "../pc";
import { place } from "./place";
import { sentStore } from "./store";

export const sent = sentStore(connection.link, chat, place);
