export type Speaker = "owner" | "assistant";

export type Quote = {
  readonly by: Speaker;
  readonly text: string;
  readonly at: number;
};

export type Line = {
  readonly id: string;
  readonly speaker: Speaker;
  readonly text: string;
  readonly at: number;
  readonly quote: Quote | null;
};

export type LinkEvent =
  | { readonly kind: "line"; readonly line: Line }
  | { readonly kind: "again" }
  | { readonly kind: "closed" };

export type Link = {
  readonly open: (receive: (event: LinkEvent) => void) => () => void;
  readonly say: (text: string, quote: Quote | null) => boolean;
  readonly close: () => void;
};
