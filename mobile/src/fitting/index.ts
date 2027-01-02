import { keepFit, type Seen } from "./store";

declare const visualViewport: Seen | null;
declare const document: {
  readonly documentElement: { readonly clientHeight: number };
  readonly body: { readonly style: { height: string; transform: string } };
};
declare function scrollTo(left: number, top: number): void;

if (visualViewport !== null) {
  keepFit(
    visualViewport,
    () => document.documentElement.clientHeight,
    (fit) => {
      const { style } = document.body;
      style.height = fit === null ? "" : `${String(fit.height)}px`;
      style.transform =
        fit === null || fit.top === 0 ? "" : `translateY(${String(fit.top)}px)`;
      if (fit !== null && fit.top > 0) {
        scrollTo(0, 0);
      }
    },
  );
}
