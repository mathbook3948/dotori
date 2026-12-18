export type Speaker = "owner" | "assistant";

export type Line = {
  readonly id: string;
  readonly speaker: Speaker;
  readonly text: string;
};

export type LinkEvent = { readonly kind: "line"; readonly line: Line };

export type Link = {
  readonly open: (receive: (event: LinkEvent) => void) => () => void;
  readonly say: (text: string) => boolean;
  readonly close: () => void;
};
