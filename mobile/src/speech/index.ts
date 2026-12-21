import { connection } from "../pc";
import { spoken } from "../words";
import { shelf } from "./shelf";
import { speechStore } from "./store";

export const speech = speechStore(connection.link, shelf, spoken);
