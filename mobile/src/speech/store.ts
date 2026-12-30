import type { Link } from "../link/link";
import { store, type Store } from "../store";
import { languageOf, speak, type Language } from "../words";
import type { Shelf } from "./shelving";

export type Voice = { readonly id: Language };

export function speechStore(
  link: Link,
  shelf: Shelf,
  first: Language,
): Store<Voice> {
  const voice = store<Voice>({ id: first }, () =>
    link.open((event) => {
      if (event.kind !== "persona" || event.persona.language === "") {
        return;
      }
      const id = languageOf(event.persona.language);
      if (id !== voice.snapshot().id) {
        shelf.write(id);
        speak(id);
        voice.change({ id });
      }
    }),
  );
  return voice;
}
