import type { SettingsValue } from "../link/link";
import { words } from "../words";

type Typed = Extract<
  SettingsValue,
  { readonly kind: "text" | "secret" | "choice" }
>;

type Field = {
  readonly shown: string;
  readonly blank: string;
  readonly longest: number | undefined;
};

export function fieldOf(value: Typed): Field {
  if (value.kind === "text") {
    return { shown: value.text, blank: value.blank, longest: value.longest };
  }
  if (value.kind === "choice") {
    return {
      shown: value.chosen,
      blank: value.blank,
      longest: value.longest ?? undefined,
    };
  }
  return {
    shown: "",
    blank: value.set ? words.secretKept : value.blank || words.secretNone,
    longest: undefined,
  };
}
