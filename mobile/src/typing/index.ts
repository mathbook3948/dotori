import { router } from "expo-router";
import { chat } from "../chat";
import { find } from "../find";
import { FIND } from "../find/where";
import { menu } from "../menu";
import { typingOn, type Keys } from "./store";

declare const document: Keys & {
  querySelector(of: string): { focus(): void } | null;
  readonly activeElement: { matches(of: string): boolean } | null;
};
declare const location: { readonly pathname: string };

const WRITES = "input, textarea, select, [contenteditable]";

function talking(): boolean {
  return (
    location.pathname === "/" &&
    !menu.snapshot() &&
    chat.snapshot().held === null &&
    document.querySelector("[aria-modal]") === null
  );
}

export const typing = typingOn(
  document,
  {
    find: talking,
    write: () => talking() && document.activeElement?.matches(WRITES) !== true,
  },
  {
    find(key) {
      key.preventDefault();
      find.again();
      router.navigate(FIND);
    },
    write: () => document.querySelector('[data-testid="composer"]')?.focus(),
  },
);
