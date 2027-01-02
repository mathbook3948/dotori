import { dusk } from "../dusk/here";
import { connection } from "../pc";
import { paint } from "./paint";
import { keepGround } from "./store";
import { tintStore } from "./tint";
import { shelf, worn } from "./worn";

declare const location: { reload(): void };

keepGround(worn, dusk, paint);

export const tint = tintStore(connection.link, worn, shelf, () =>
  location.reload(),
);
