import type { Store } from "../store";
import { tokens } from "../theme.gen";
import type { Tint } from "./tint";

export type Ground = {
  readonly canvas: string;
  readonly scheme: "light" | "dark";
};

export function groundOf({ theme, look }: Tint, dusk: boolean): Ground {
  const dark = look === "system" ? dusk : look === "dark";
  const scheme = dark ? "dark" : "light";
  return { canvas: tokens.colors[theme][scheme].canvas, scheme };
}

export function keepGround(
  worn: Store<Tint>,
  dusk: Store<boolean>,
  paint: (ground: Ground) => void,
): void {
  function painted() {
    paint(groundOf(worn.snapshot(), dusk.snapshot()));
  }

  painted();
  worn.subscribe(painted);
  dusk.subscribe(painted);
}
