import { heldShelf } from "../speech/shelving";
import { store } from "../store";
import { tintOf, type Tint } from "./tint";

export const shelf = heldShelf();

export const worn = store<Tint>(tintOf(null));
