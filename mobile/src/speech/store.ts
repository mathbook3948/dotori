import type { Link } from "../link/link";
import { languageOf, speak, type Language } from "../words";
import type { Shelf } from "./shelving";

export type Voice = { readonly id: Language };

export type SpeechStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Voice;
};

export function speechStore(
  link: Link,
  shelf: Shelf,
  first: Language,
): SpeechStore {
  const listeners = new Set<() => void>();
  let voice: Voice = { id: first };
  let unhear: (() => void) | null = null;

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (unhear === null) {
        unhear = link.open((event) => {
          if (event.kind !== "persona" || event.persona.language === "") {
            return;
          }
          const heard = languageOf(event.persona.language);
          if (heard === voice.id) {
            return;
          }
          voice = { id: heard };
          shelf.write(heard);
          speak(heard);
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
    snapshot: () => voice,
  };
}
