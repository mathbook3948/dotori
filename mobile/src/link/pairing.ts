import type { Link } from "./link";

export type Pc = {
  readonly key: string;
  readonly name: string;
  readonly address: string;
};

export type JoinFailure = "unreadable" | "other-version" | "refused" | "failed";

export type Joined =
  | { readonly kind: "joined"; readonly pc: Pc }
  | { readonly kind: "failed"; readonly why: JoinFailure };

export type Pairing = {
  readonly kept: () => Promise<Pc | null>;
  readonly keep: (pc: Pc) => Promise<void>;
  readonly join: (code: string) => Promise<Joined>;
  readonly open: (pc: Pc) => Promise<Link | null>;
};
