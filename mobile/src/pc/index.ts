import { pairing } from "../link";
import { connectionStore } from "./store";

export const connection = connectionStore(pairing);
