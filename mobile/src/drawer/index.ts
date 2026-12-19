import { connection } from "../pc";
import { drawerStore } from "./store";

export const drawer = drawerStore(connection.link);
