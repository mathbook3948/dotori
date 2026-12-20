import { FIRST, shapes, textures } from "../character.gen";
import type { Link, Persona } from "../link/link";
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

export const FIRST_LOOK: Look = {
  name: words.assistant,
  kind: FIRST.kind,
  texture: FIRST.texture,
  body: FIRST.body,
  top: FIRST.top,
};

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
  return {
    name: persona.name.trim() === "" ? FIRST_LOOK.name : persona.name,
    kind: known(shapes, persona.kind.replaceAll("-", "_"), FIRST_LOOK.kind),
    texture: known(textures, persona.texture, FIRST_LOOK.texture),
    body: known(paints.light, persona.body, FIRST_LOOK.body),
    top: known(paints.light, persona.top, FIRST_LOOK.top),
  };
}

export type PersonaStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Look;
};

export function personaStore(link: Link): PersonaStore {
  const listeners = new Set<() => void>();
  let look = FIRST_LOOK;
  let unhear: (() => void) | null = null;

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind !== "persona") {
            return;
          }
          const heard = lookOf(event.persona);
          if (
            heard.name === look.name &&
            heard.kind === look.kind &&
            heard.texture === look.texture &&
            heard.body === look.body &&
            heard.top === look.top
          ) {
            return;
          }
          look = heard;
          for (const told of listeners) {
            told();
          }
        });
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          unhear?.();
          unhear = null;
        }
      };
    },
    snapshot: () => look,
  };
}
