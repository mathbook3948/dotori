import { back } from "../back";
import { sampledPlaces } from "../link";
import { menuStore } from "./store";

export const menu = menuStore(back, sampledPlaces);
