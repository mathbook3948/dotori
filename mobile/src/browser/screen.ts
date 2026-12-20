export type Mode = "idle" | "agent" | "waiting" | "owner";

export type Named = { readonly id: string; readonly label: string };

export type CardField = Named & { readonly secret: boolean };

export type CardCheck = Named & { readonly on: boolean };

export type FillCard = {
  readonly kind: "fill";
  readonly id: number;
  readonly title: string;
  readonly hint: string | null;
  readonly host: string;
  readonly fields: readonly CardField[];
  readonly checks: readonly CardCheck[];
  readonly submit: Named;
  readonly links: readonly Named[];
  readonly keep: { readonly on: boolean; readonly id: string | null } | null;
};

export type LogInCard = {
  readonly kind: "logIn";
  readonly id: number;
  readonly site: string;
  readonly accounts: readonly Account[];
  readonly host: string;
  readonly path: string;
};

export type Account = { readonly id: string; readonly name: string | null };

export type BrowserCard = FillCard | LogInCard;

export type SiteLogin = {
  readonly id: number;
  readonly site: string;
  readonly realm: string | null;
  readonly again: boolean;
};

export type PageAsk = { readonly id: number; readonly text: string };

export type ScreenState = {
  readonly mode: Mode;
  readonly url: string | null;
  readonly asked: PageAsk | null;
  readonly login: SiteLogin | null;
  readonly card: BrowserCard | null;
};

export type Picture = {
  readonly uri: string;
  readonly width: number;
  readonly height: number;
};

export type ScreenSaid =
  | { readonly kind: "state"; readonly state: ScreenState }
  | { readonly kind: "frame"; readonly picture: Picture };

const MODES: ReadonlyMap<unknown, Mode> = new Map<unknown, Mode>([
  ["agent", "agent"],
  ["waiting", "waiting"],
  ["owner", "owner"],
]);

function field(said: unknown, name: string): unknown {
  return typeof said === "object" && said !== null && name in said
    ? Reflect.get(said, name)
    : null;
}

function text(said: unknown, name: string): string {
  const value = field(said, name);
  return typeof value === "string" ? value : "";
}

function filledText(said: unknown, name: string): string | null {
  const value = text(said, name);
  return value === "" ? null : value;
}

function whole(said: unknown, name: string): number | null {
  const value = field(said, name);
  return typeof value === "number" && Number.isInteger(value) && value >= 0
    ? value
    : null;
}

function list(said: unknown, name: string): readonly unknown[] {
  const value = field(said, name);
  return Array.isArray(value) ? value : [];
}

function named(said: unknown): Named | null {
  const at = whole(said, "ref");
  return at === null ? null : { id: String(at), label: text(said, "label") };
}

function namedAll(said: unknown, name: string): readonly Named[] {
  return list(said, name).flatMap((one) => {
    const found = named(one);
    return found === null ? [] : [found];
  });
}

function fillOf(card: unknown, id: number): FillCard | null {
  const submit = named(field(card, "submit"));
  if (submit === null) {
    return null;
  }
  const keep = field(card, "keep");
  const askId = field(keep, "ask_id");
  return {
    kind: "fill",
    id,
    title: text(card, "title"),
    hint: filledText(card, "hint"),
    host: text(card, "host"),
    fields: list(card, "fields").flatMap((one) => {
      const found = named(one);
      return found === null
        ? []
        : [{ ...found, secret: field(one, "kind") === "secret" }];
    }),
    checks: list(card, "checks").flatMap((one) => {
      const found = named(one);
      return found === null
        ? []
        : [{ ...found, on: field(one, "on") === true }];
    }),
    submit,
    links: namedAll(card, "links"),
    keep:
      typeof keep === "object" && keep !== null
        ? {
            on: field(keep, "on") === true,
            id: typeof askId === "string" ? askId : null,
          }
        : null,
  };
}

function cardOf(card: unknown): BrowserCard | null {
  const id = whole(card, "id");
  if (id === null) {
    return null;
  }
  if (field(card, "kind") === "fill") {
    return fillOf(card, id);
  }
  if (field(card, "kind") !== "log_in") {
    return null;
  }
  return {
    kind: "logIn",
    id,
    site: text(card, "site"),
    accounts: list(card, "accounts").map((account, n) => ({
      id: String(n),
      name: typeof account === "string" ? account : null,
    })),
    host: text(card, "host"),
    path: text(card, "path"),
  };
}

function loginOf(login: unknown): SiteLogin | null {
  const id = whole(login, "id");
  if (id === null) {
    return null;
  }
  const origin = text(login, "origin");
  const split = origin.indexOf("://");
  return {
    id,
    site: split === -1 ? origin : origin.slice(split + 3),
    realm: filledText(login, "realm"),
    again: field(login, "again") === true,
  };
}

function stateOf(said: unknown): ScreenState {
  const ask = whole(said, "ask");
  const asked = filledText(said, "asked");
  return {
    mode: MODES.get(field(said, "mode")) ?? "idle",
    url: filledText(said, "url"),
    asked: ask === null || asked === null ? null : { id: ask, text: asked },
    login: loginOf(field(said, "login")),
    card: cardOf(field(said, "card")),
  };
}

function size(said: unknown, name: string): number {
  const value = field(said, name);
  return typeof value === "number" && value > 0 ? value : 1;
}

export function screenSaid(line: string): ScreenSaid | null {
  let said: unknown;
  try {
    said = JSON.parse(line);
  } catch {
    return null;
  }
  if (field(said, "kind") === "state") {
    return { kind: "state", state: stateOf(said) };
  }
  const jpeg = field(said, "jpeg");
  if (field(said, "kind") !== "frame" || typeof jpeg !== "string") {
    return null;
  }
  return {
    kind: "frame",
    picture: {
      uri: `data:image/jpeg;base64,${jpeg}`,
      width: size(said, "width"),
      height: size(said, "height"),
    },
  };
}

export type CardAnswer = {
  readonly values: Readonly<Record<string, string>>;
  readonly checks: Readonly<Record<string, boolean>>;
  readonly keep: { readonly on: boolean; readonly id: string } | null;
};

export function pressLine(
  card: FillCard,
  at: string,
  answer: CardAnswer,
): string {
  const submitted = at === card.submit.id;
  const keep = answer.keep;
  return JSON.stringify({
    kind: "fill",
    id: card.id,
    press: Number(at),
    values: submitted
      ? card.fields.map((one) => ({
          ref: Number(one.id),
          value: answer.values[one.id] ?? "",
        }))
      : [],
    checks: submitted
      ? card.checks.map((one) => ({
          ref: Number(one.id),
          on: answer.checks[one.id] ?? one.on,
        }))
      : [],
    keep:
      submitted && keep !== null && keep.on
        ? { id: card.keep?.id === null ? null : keep.id }
        : null,
  });
}

export function cardLaterLine(id: number): string {
  return JSON.stringify({ kind: "fill", id, later: true });
}

export function askLaterLine(id: number): string {
  return JSON.stringify({ kind: "ask", id, later: true });
}

export function allowLine(
  id: number,
  allow: boolean,
  trust: boolean,
  account: number,
): string {
  return JSON.stringify({
    kind: "fill",
    id,
    allow,
    trust: allow && trust,
    account,
  });
}

export function authLine(
  id: number,
  given: { readonly name: string; readonly secret: string } | null,
): string {
  return JSON.stringify(
    given === null
      ? { kind: "auth", id, cancel: true }
      : { kind: "auth", id, username: given.name, password: given.secret },
  );
}
