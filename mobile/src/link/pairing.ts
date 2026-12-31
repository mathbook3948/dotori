import type { Link, LinkEvent } from "./link";

export type Pc = {
  readonly key: string;
  readonly name: string;
  readonly addresses: readonly string[];
};

export type JoinFailure = "unreadable" | "other-version" | "refused" | "failed";

export type Joined =
  | { readonly kind: "joined"; readonly pc: Pc }
  | { readonly kind: "failed"; readonly why: JoinFailure };

export type Opened =
  | { readonly kind: "opened"; readonly link: Link; readonly address: string }
  | { readonly kind: "failed"; readonly why: JoinFailure }
  | { readonly kind: "removed" };

export const WAITS_IT_OUT: JoinFailure = "refused";

export type Pairing = {
  readonly kept: () => Promise<readonly Pc[]>;
  readonly keep: (pcs: readonly Pc[]) => Promise<void>;
  readonly join: (code: string) => Promise<Joined>;
  readonly welcomed?: () => Promise<string | null>;
  readonly open: (pc: Pc) => Promise<Opened>;
  readonly seal: () => Promise<string>;
  readonly forget: () => Promise<void>;
  readonly recall: (topic?: string | null) => readonly LinkEvent[] | null;
};
