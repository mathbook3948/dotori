import type { Store } from "../store";
import { tokens } from "../theme.gen";
import type { Tint } from "./tint";

export type Dusk = {
  readonly matches: boolean;
  readonly addEventListener: (kind: "change", then: () => void) => void;
};

export function keepGround(
  worn: Store<Tint>,
  dusk: Dusk,
  paint: (canvas: string, scheme: "light" | "dark") => void,
): void {
  function painted() {
    const { theme, look } = worn.snapshot();
    const dark = look === "system" ? dusk.matches : look === "dark";
    const scheme = dark ? "dark" : "light";
    paint(tokens.colors[theme][scheme].canvas, scheme);
  }

  painted();
  worn.subscribe(painted);
  dusk.addEventListener("change", painted);
}
