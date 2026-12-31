import { pickingStore, type Board } from "./store";

declare const document: Board & {
  getElementById(
    id: string,
  ): { scrollIntoView(how: { readonly block: "nearest" }): void } | null;
};

export const picking = pickingStore(document, (id) =>
  document.getElementById(id)?.scrollIntoView({ block: "nearest" }),
);
