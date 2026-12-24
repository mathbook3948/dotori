import { sampledPlaces } from "../link";
import { connection } from "../pc";
import { glanceStore } from "./store";

export const glance = glanceStore(connection.link, sampledPlaces);
