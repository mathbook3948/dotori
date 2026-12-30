import { FIRST, shapes, textures } from "../character.gen";
import type { Link, Persona } from "../link/link";
import { store, type OwnStore, type Store } from "../store";
import { paints } from "../theme";
import { words } from "../words";

export type Kind = keyof typeof shapes;
export type Texture = keyof typeof textures;
export type Paint = keyof (typeof paints)["light"];

export type Look = {
  readonly name: string;
  readonly kind: Kind;
  readonly texture: Texture;
  readonly body: Paint;
  readonly top: Paint;
};

export function firstLook(): Look {
  return {
    name: words.assistant,
    kind: FIRST.kind,
    texture: FIRST.texture,
    body: FIRST.body,
    top: FIRST.top,
  };
}

function isKey<T extends string>(
  from: Readonly<Record<T, unknown>>,
  name: string,
): name is T {
  return Object.hasOwn(from, name);
}

function known<T extends string>(
  from: Readonly<Record<T, unknown>>,
  name: string,
  otherwise: T,
): T {
  return isKey(from, name) ? name : otherwise;
}

export function lookOf(persona: Persona): Look {
  const first = firstLook();
  return {
    name: persona.name.trim() === "" ? first.name : persona.name,
    kind: known(shapes, persona.kind, first.kind),
    texture: known(textures, persona.texture, first.texture),
    body: known(paints.light, persona.body, first.body),
    top: known(paints.light, persona.top, first.top),
  };
}

export function personaStore(link: Link): Store<Look> {
  const look: OwnStore<Look> = store(firstLook(), () =>
    link.open((event) => {
      if (event.kind !== "persona") {
        return;
      }
      const heard = lookOf(event.persona);
      const shown = look.snapshot();
      if (
        heard.name !== shown.name ||
        heard.kind !== shown.kind ||
        heard.texture !== shown.texture ||
        heard.body !== shown.body ||
        heard.top !== shown.top
      ) {
        look.change(heard);
      }
    }),
  );
  return look;
}
