export type Speaker = "owner" | "assistant";

export type Quote = {
  readonly by: Speaker;
  readonly text: string;
  readonly at: number;
};

export type Run = {
  readonly text: string;
  readonly bold: boolean;
  readonly code: boolean;
};

export type Word = readonly Run[];

export type Cell = readonly Word[];

export type Align = "start" | "center" | "end";

export type Block =
  | { readonly kind: "gap" }
  | { readonly kind: "line"; readonly words: readonly Word[] }
  | { readonly kind: "heading"; readonly words: readonly Word[] }
  | {
      readonly kind: "item";
      readonly depth: number;
      readonly mark: string;
      readonly words: readonly Word[];
    }
  | { readonly kind: "code"; readonly lines: readonly string[] }
  | {
      readonly kind: "table";
      readonly columns: readonly Align[];
      readonly head: readonly Cell[];
      readonly rows: readonly (readonly Cell[])[];
    };

export type Line = {
  readonly id: string;
  readonly speaker: Speaker;
  readonly text: string;
  readonly blocks: readonly Block[];
  readonly at: number;
  readonly quote: Quote | null;
};

export type LinkEvent =
  | { readonly kind: "line"; readonly line: Line }
  | { readonly kind: "again" }
  | { readonly kind: "working"; readonly busy: boolean }
  | { readonly kind: "closed" };

export type Link = {
  readonly open: (receive: (event: LinkEvent) => void) => () => void;
  readonly say: (text: string, quote: Quote | null) => boolean;
  readonly close: () => void;
};
