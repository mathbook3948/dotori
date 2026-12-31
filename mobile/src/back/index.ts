import { router } from "expo-router";
import { BROWSER } from "../browser/where";
import { backByEscape, type Keys } from "./store";

declare const document: Keys & {
  querySelector(of: string): object | null;
  readonly activeElement: { blur(): void } | null;
};
declare const location: { readonly pathname: string };

export const back = backByEscape(
  document,
  () =>
    document.querySelector("[aria-modal]") !== null ||
    location.pathname === BROWSER,
  () => {
    if (router.canGoBack()) {
      document.activeElement?.blur();
      router.back();
    }
  },
);
