import { connection } from "../pc";
import { keepGround, type Dusk } from "./store";
import { tintStore } from "./tint";
import { shelf, worn } from "./worn";

type Painted = {
  readonly style: { backgroundColor: string; colorScheme: string };
};

declare const document: {
  readonly documentElement: Painted;
  readonly body: Painted;
  querySelectorAll(named: string): Iterable<{ content: string }>;
};
declare const location: { reload(): void };
declare const matchMedia: (query: string) => Dusk;

keepGround(
  worn,
  matchMedia("(prefers-color-scheme: dark)"),
  (canvas, scheme) => {
    for (const { style } of [document.documentElement, document.body]) {
      style.backgroundColor = canvas;
      style.colorScheme = scheme;
    }
    for (const bar of document.querySelectorAll("meta[name=theme-color]")) {
      bar.content = canvas;
    }
  },
);

export const tint = tintStore(connection.link, worn, shelf, () =>
  location.reload(),
);
