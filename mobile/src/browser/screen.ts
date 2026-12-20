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

export type PickOption = {
  readonly id: string;
  readonly label: string;
  readonly disabled: boolean;
};

export type Picker = { readonly id: string } & (
  | {
      readonly kind: "select";
      readonly selected: number;
      readonly options: readonly PickOption[];
    }
  | { readonly kind: "value"; readonly type: string; readonly value: string }
  | { readonly kind: "files" }
  | {
      readonly kind: "dialog";
      readonly asks: boolean;
      readonly message: string;
      readonly value: string | null;
    }
);

export type ScreenState = {
  readonly mode: Mode;
  readonly url: string | null;
  readonly asked: PageAsk | null;
  readonly login: SiteLogin | null;
  readonly card: BrowserCard | null;
  readonly picker: Picker | null;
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

function pickerOf(picker: unknown): Picker | null {
  const kind = field(picker, "kind");
  const id = `${String(kind)}@${String(field(picker, "x"))},${String(field(picker, "y"))}`;
  if (kind === "files") {
    return { id, kind };
  }
  if (kind === "dialog") {
    const type = field(picker, "type");
    return {
      id: `${id}:${text(picker, "message")}`,
      kind,
      asks: type !== "alert",
      message: text(picker, "message"),
      value: type === "prompt" ? text(picker, "value") : null,
    };
  }
  if (kind === "value") {
    return {
      id,
      kind,
      type: text(picker, "type"),
      value: text(picker, "value"),
    };
  }
  if (kind !== "select") {
    return null;
  }
  const selected = field(picker, "selected");
  return {
    id,
    kind,
    selected:
      typeof selected === "number" && Number.isInteger(selected)
        ? selected
        : -1,
    options: list(picker, "options").map((one, n) => ({
      id: String(n),
      label: text(one, "label"),
      disabled: field(one, "disabled") === true,
    })),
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
    picker: pickerOf(field(said, "picker")),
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

export function takeLine(): string {
  return JSON.stringify({ kind: "take" });
}

export function giveLine(ask: number | null): string {
  return JSON.stringify(
    ask === null ? { kind: "give" } : { kind: "give", ask },
  );
}

export type OnPage = { readonly x: number; readonly y: number };

export type Button = "left" | "right";

function mouseLine(
  event: "move" | "down" | "up",
  at: OnPage,
  button: Button,
): string {
  return JSON.stringify({
    kind: "mouse",
    event,
    x: at.x,
    y: at.y,
    button: event === "move" ? "none" : button,
    clicks: event === "move" ? 0 : 1,
  });
}

export function clickLines(at: OnPage, button: Button): readonly string[] {
  return [
    mouseLine("move", at, button),
    mouseLine("down", at, button),
    mouseLine("up", at, button),
  ];
}

export function tapLines(at: OnPage): readonly string[] {
  return clickLines(at, "left");
}

export function moveLine(at: OnPage): string {
  return mouseLine("move", at, "left");
}

export function holdLines(at: OnPage): readonly string[] {
  return [mouseLine("move", at, "left"), mouseLine("down", at, "left")];
}

export function letGoLine(at: OnPage): string {
  return mouseLine("up", at, "left");
}

export function heldAfter(line: string, was: OnPage | null): OnPage | null {
  let said: unknown;
  try {
    said = JSON.parse(line);
  } catch {
    return was;
  }
  const event = field(said, "event");
  const x = field(said, "x");
  const y = field(said, "y");
  if (
    field(said, "kind") !== "mouse" ||
    typeof x !== "number" ||
    typeof y !== "number"
  ) {
    return was;
  }
  const left = field(said, "button") === "left";
  if (left && event === "up") {
    return null;
  }
  if ((left && event === "down") || (event === "move" && was !== null)) {
    return { x, y };
  }
  return was;
}

export function textLine(text: string): string {
  return JSON.stringify({ kind: "text", text });
}

export function wheelLine(at: OnPage, dx: number, dy: number): string {
  return JSON.stringify({ kind: "wheel", x: at.x, y: at.y, dx, dy });
}

export type NamedKey = "Backspace" | "Enter";

const KEY_CODES: Readonly<Record<NamedKey, readonly [number, string]>> = {
  Backspace: [8, ""],
  Enter: [13, "\r"],
};

export function keyLines(key: NamedKey): readonly string[] {
  const [code, typed] = KEY_CODES[key];
  return [
    JSON.stringify({ kind: "key", event: "down", key, code, text: typed }),
    JSON.stringify({ kind: "key", event: "up", key, code }),
  ];
}

export function typedLines(before: string, after: string): readonly string[] {
  const was = Array.from(before);
  const now = Array.from(after);
  const longest = Math.min(was.length, now.length);
  const kept = Array.from({ length: longest }).findIndex(
    (_, at) => was[at] !== now[at],
  );
  const same = kept === -1 ? longest : kept;
  const added = now.slice(same).join("");
  const erased = was.slice(same).flatMap(() => keyLines("Backspace"));
  return added === "" ? erased : [...erased, textLine(added)];
}

export function pickLine(value: number | string): string {
  return JSON.stringify({ kind: "pick", value });
}

export function answerLine(accept: boolean, typed: string | null): string {
  return JSON.stringify(
    typed === null
      ? { kind: "pick", accept }
      : { kind: "pick", accept, text: typed },
  );
}

export function pickCancelLine(): string {
  return JSON.stringify({ kind: "pick", cancel: true });
}
