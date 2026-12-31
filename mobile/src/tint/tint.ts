import type { Link } from "../link/link";
import type { Shelf } from "../speech/shelving";
import { store, type OwnStore, type Store } from "../store";
import { tokens } from "../theme.gen";

const { logo: _logo, character: _character, ...themes } = tokens.colors;

export type Theme = keyof typeof themes;

export type Tint = {
  readonly theme: Theme;
  readonly look: "system" | "light" | "dark";
};

const FIRST: Tint = { theme: "acorn", look: "system" };

function isTheme(name: string | undefined): name is Theme {
  return name !== undefined && Object.hasOwn(themes, name);
}

export function tintOf(said: string | null): Tint {
  const [theme, look] = (said ?? "").split(" ");
  return {
    theme: isTheme(theme) ? theme : FIRST.theme,
    look: look === "light" || look === "dark" ? look : FIRST.look,
  };
}

export function tintStore(
  link: Link,
  worn: OwnStore<Tint>,
  shelf: Shelf,
  startOver: () => void,
): Store<Tint> {
  return store(worn.snapshot(), () =>
    link.open((event) => {
      if (event.kind !== "persona") {
        return;
      }
      const was = worn.snapshot();
      const said = `${event.persona.theme ?? ""} ${event.persona.look ?? ""}`;
      const now = tintOf(said);
      if (now.theme === was.theme && now.look === was.look) {
        return;
      }
      shelf.write(said);
      if (now.theme === was.theme) {
        worn.change(now);
      } else {
        startOver();
      }
    }),
  );
}
