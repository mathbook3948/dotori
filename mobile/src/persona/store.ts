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

export type PersonaStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Look;
};

export function personaStore(link: Link): PersonaStore {
  const listeners = new Set<() => void>();
  let look = firstLook();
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
