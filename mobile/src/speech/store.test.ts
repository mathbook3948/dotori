import { expect, test } from "bun:test";
import type { Persona } from "../link/link";
import { quietLink } from "../link/quiet";
import { speak, words, wordsFor } from "../words";
import { heldShelf } from "./shelving";
import { speechStore } from "./store";

function persona(language: string): Persona {
  return {
    name: "도토리",
    language,
    kind: "acorn",
    texture: "plain",
    body: "acorn",
    top: "bark",
  };
}

test("the phone speaks the language the PC's settings keep and keeps it for the next start", () => {
  const { link, send } = quietLink();
  const shelf = heldShelf();
  const store = speechStore(link, shelf, "en");
  let told = 0;
  const stop = store.subscribe(() => {
    told += 1;
  });

  send({ kind: "persona", persona: persona("ko") });

  expect(store.snapshot()).toEqual({ id: "ko" });
  expect(words.settings).toBe(wordsFor("ko").settings);
  expect(shelf.read()).toBe("ko");
  expect(told).toBe(1);
  stop();
  speak("ko");
});

test("a PC that names no language, or the one already spoken, changes nothing", () => {
  const { link, send } = quietLink();
  const shelf = heldShelf();
  const store = speechStore(link, shelf, "ko");
  let told = 0;
  const stop = store.subscribe(() => {
    told += 1;
  });

  send({ kind: "persona", persona: persona("") });
  send({ kind: "persona", persona: persona("ko") });

  expect(told).toBe(0);
  expect(shelf.read()).toBeNull();
  stop();
});
