import type { Ground } from "./store";

type Painted = {
  readonly style: { backgroundColor: string; colorScheme: string };
};

declare const document: {
  readonly documentElement: Painted;
  readonly body: Painted;
  querySelectorAll(named: string): Iterable<{ content: string }>;
};

export function paint({ canvas, scheme }: Ground): void {
  for (const { style } of [document.documentElement, document.body]) {
    style.backgroundColor = canvas;
    style.colorScheme = scheme;
  }
  for (const bar of document.querySelectorAll("meta[name=theme-color]")) {
    bar.content = canvas;
  }
}
