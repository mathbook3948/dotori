import type { Drawn } from "./fit";

type Range = {
  readonly selectNodeContents: (node: unknown) => void;
  readonly getClientRects: () => Iterable<Drawn>;
};

type Page = { readonly createRange: () => Range };

function isPage(value: unknown): value is Page {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof Reflect.get(value, "createRange") === "function"
  );
}

export function drawnText(node: unknown): readonly Drawn[] {
  const page: unknown =
    typeof node === "object" && node !== null
      ? Reflect.get(node, "ownerDocument")
      : null;
  if (!isPage(page)) {
    return [];
  }
  const range = page.createRange();
  range.selectNodeContents(node);
  return [...range.getClientRects()].map((rect) => ({
    left: rect.left,
    top: rect.top,
    width: rect.width,
  }));
}
