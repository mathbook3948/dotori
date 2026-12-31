import { connection } from "../pc";
import { tintStore } from "./tint";
import { shelf, worn } from "./worn";

declare const location: { reload(): void };

export const tint = tintStore(connection.link, worn, shelf, () =>
  location.reload(),
);
