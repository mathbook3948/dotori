import { paint } from "./paint";
import { groundOf } from "./store";
import { worn } from "./worn";

declare const matchMedia: (query: string) => { readonly matches: boolean };

paint(
  groundOf(worn.snapshot(), matchMedia("(prefers-color-scheme: dark)").matches),
);
