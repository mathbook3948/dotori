import { expect, test } from "bun:test";
import {
  allowLine,
  answerLine,
  askLaterLine,
  authLine,
  cardLaterLine,
  clickLines,
  giveLine,
  holdLines,
  letGoLine,
  moveLine,
  textLine,
  keyLines,
  pickCancelLine,
  pickLine,
  pressLine,
  screenSaid,
  takeLine,
  tapLines,
  typedLines,
  wheelLine,
  type FillCard,
} from "./screen";

const FILL = {
  kind: "fill",
  id: 3,
  title: "Log in",
  hint: "",
  host: "shop.example.com",
  fields: [
    { ref: 10, label: "ID", kind: "text" },
    { ref: 11, label: "Password", kind: "secret" },
    { label: "no ref" },
  ],
  checks: [{ ref: 12, label: "Stay in", on: true }],
  submit: { ref: 13, label: "Log in" },
  links: [{ ref: 14, label: "Forgot?" }],
  keep: { on: false, ask_id: "" },
};

function state(extra: object): string {
  return JSON.stringify({ kind: "state", mode: "agent", ...extra });
}

test("a fill card reads with its fields, ticks, button and links", () => {
  const said = screenSaid(state({ card: FILL }));
  expect(said?.kind === "state" ? said.state.card : null).toEqual({
    kind: "fill",
    id: 3,
    title: "Log in",
    hint: null,
    host: "shop.example.com",
    fields: [
      { id: "10", label: "ID", secret: false },
      { id: "11", label: "Password", secret: true },
    ],
    checks: [{ id: "12", label: "Stay in", on: true }],
    submit: { id: "13", label: "Log in" },
    links: [{ id: "14", label: "Forgot?" }],
    keep: { on: false, id: "" },
  });
});

test("a card with no button, or of another kind, is passed over", () => {
  const noButton = screenSaid(state({ card: { ...FILL, submit: null } }));
  expect(noButton?.kind === "state" ? noButton.state.card : "x").toBeNull();
  const other = screenSaid(state({ card: { kind: "other", id: 1 } }));
  expect(other?.kind === "state" ? other.state.card : "x").toBeNull();
});

test("a log in card numbers its accounts, and one with no id says so", () => {
  const said = screenSaid(
    state({
      card: {
        kind: "log_in",
        id: 4,
        site: "Shop",
        accounts: ["mina", null],
        host: "shop.example.com",
        path: "/login",
      },
    }),
  );
  expect(said?.kind === "state" ? said.state.card : null).toEqual({
    kind: "logIn",
    id: 4,
    site: "Shop",
    accounts: [
      { id: "0", name: "mina" },
      { id: "1", name: null },
    ],
    host: "shop.example.com",
    path: "/login",
  });
});

test("a site's login and what dotori asks on the page read from the state", () => {
  const said = screenSaid(
    state({
      ask: 7,
      asked: "Press the check",
      login: {
        id: 2,
        origin: "https://intra.example.com",
        realm: "Sign in to dotori",
        again: true,
      },
    }),
  );
  expect(said).toEqual({
    kind: "state",
    state: {
      mode: "agent",
      url: null,
      asked: { id: 7, text: "Press the check" },
      login: { id: 2, site: "https://intra.example.com", again: true },
      card: null,
      picker: null,
    },
  });
  expect(screenSaid("not json")).toBeNull();
  expect(screenSaid('{"kind":"pointer","x":1,"y":2}')).toBeNull();
});

test("a frame becomes a picture the phone can draw", () => {
  expect(
    screenSaid('{"kind":"frame","jpeg":"AAAA","width":1280,"height":800}'),
  ).toEqual({
    kind: "frame",
    picture: { uri: "data:image/jpeg;base64,AAAA", width: 1280, height: 800 },
  });
});

test("answers go back as the screen door reads them", () => {
  const said = screenSaid(
    state({ card: { ...FILL, keep: { on: true, ask_id: "mina" } } }),
  );
  const card = said?.kind === "state" ? said.state.card : null;
  if (card?.kind !== "fill") {
    throw new Error("a fill card");
  }
  const answer = {
    values: { "10": "mina", "11": "pw" },
    checks: { "12": false },
    keep: { on: true, id: "mina.k" },
  };
  expect(JSON.parse(pressLine(card, "13", answer))).toEqual({
    kind: "fill",
    id: 3,
    press: 13,
    values: [
      { ref: 10, value: "mina" },
      { ref: 11, value: "pw" },
    ],
    checks: [{ ref: 12, on: false }],
    keep: { id: "mina.k" },
  });
  expect(JSON.parse(pressLine(card, "14", answer))).toEqual({
    kind: "fill",
    id: 3,
    press: 14,
    values: [],
    checks: [],
    keep: null,
  });
  const noAsk: FillCard = { ...card, keep: { on: true, id: null } };
  expect(JSON.parse(pressLine(noAsk, "13", answer)).keep).toEqual({ id: null });
  expect(JSON.parse(cardLaterLine(3))).toEqual({
    kind: "fill",
    id: 3,
    later: true,
  });
  expect(JSON.parse(askLaterLine(7))).toEqual({
    kind: "ask",
    id: 7,
    later: true,
  });
  expect(JSON.parse(allowLine(4, true, true, 1))).toEqual({
    kind: "fill",
    id: 4,
    allow: true,
    trust: true,
    account: 1,
  });
  expect(JSON.parse(allowLine(4, false, true, 0)).trust).toBe(false);
  expect(JSON.parse(authLine(2, { name: "a", secret: "b" }))).toEqual({
    kind: "auth",
    id: 2,
    username: "a",
    password: "b",
  });
  expect(JSON.parse(authLine(2, null))).toEqual({
    kind: "auth",
    id: 2,
    cancel: true,
  });
});

test("a picker the page opened reads from the state", () => {
  const select = screenSaid(
    state({
      mode: "owner",
      picker: {
        kind: "select",
        selected: 1,
        options: [{ label: "Seoul" }, { label: "Busan", disabled: true }],
        x: 4,
        y: 9,
      },
    }),
  );
  expect(select?.kind === "state" ? select.state.picker : null).toEqual({
    id: "select@4,9",
    kind: "select",
    selected: 1,
    options: [
      { id: "0", label: "Seoul", disabled: false },
      { id: "1", label: "Busan", disabled: true },
    ],
  });
  const value = screenSaid(
    state({ picker: { kind: "value", type: "date", value: "2026-12-20" } }),
  );
  expect(value?.kind === "state" ? value.state.picker : null).toEqual({
    id: "value@null,null",
    kind: "value",
    type: "date",
    value: "2026-12-20",
  });
  const dialog = screenSaid(
    state({
      picker: {
        kind: "dialog",
        type: "prompt",
        message: "Name?",
        value: "Yuno",
      },
    }),
  );
  expect(dialog?.kind === "state" ? dialog.state.picker : null).toEqual({
    id: "dialog@null,null:Name?",
    kind: "dialog",
    asks: true,
    message: "Name?",
    value: "Yuno",
  });
  const alert = screenSaid(
    state({ picker: { kind: "dialog", type: "alert", message: "Saved" } }),
  );
  expect(
    alert?.kind === "state" && alert.state.picker?.kind === "dialog"
      ? [alert.state.picker.asks, alert.state.picker.value]
      : null,
  ).toEqual([false, null]);
  const none = screenSaid(state({ picker: { kind: "camera" } }));
  expect(none?.kind === "state" ? none.state.picker : "?").toBeNull();
});

test("a right click, a held press and its release, and pasted text read as the browser reads them", () => {
  expect(JSON.parse(clickLines({ x: 1, y: 2 }, "right")[1] ?? "")).toEqual({
    kind: "mouse",
    event: "down",
    x: 1,
    y: 2,
    button: "right",
    clicks: 1,
  });
  expect(
    holdLines({ x: 1, y: 2 }).map((line) => JSON.parse(line).event),
  ).toEqual(["move", "down"]);
  expect(JSON.parse(letGoLine({ x: 3, y: 4 }))).toMatchObject({
    event: "up",
    x: 3,
    y: 4,
    button: "left",
  });
  expect(JSON.parse(moveLine({ x: 3, y: 4 }))).toMatchObject({
    event: "move",
    button: "none",
  });
  expect(JSON.parse(textLine("붙여"))).toEqual({ kind: "text", text: "붙여" });
});

test("a tap is a move, a press, and a release at one point on the page", () => {
  expect(tapLines({ x: 10, y: 20 }).map((line) => JSON.parse(line))).toEqual([
    { kind: "mouse", event: "move", x: 10, y: 20, button: "none", clicks: 0 },
    { kind: "mouse", event: "down", x: 10, y: 20, button: "left", clicks: 1 },
    { kind: "mouse", event: "up", x: 10, y: 20, button: "left", clicks: 1 },
  ]);
});

test("typing sends only what changed, erasing back to where the text differs", () => {
  const sent = (before: string, after: string) =>
    typedLines(before, after).map((line) => JSON.parse(line));
  expect(sent("", "a")).toEqual([{ kind: "text", text: "a" }]);
  expect(sent("ab", "abc")).toEqual([{ kind: "text", text: "c" }]);
  const erase = [
    { kind: "key", event: "down", key: "Backspace", code: 8, text: "" },
    { kind: "key", event: "up", key: "Backspace", code: 8 },
  ];
  expect(sent("abc", "ab")).toEqual(erase);
  expect(sent("ㅎ", "하")).toEqual([...erase, { kind: "text", text: "하" }]);
  expect(sent("한", "한")).toEqual([]);
  expect(sent("😀", "")).toEqual(erase);
});

test("the owner's lines ask the browser in the words it reads", () => {
  expect(JSON.parse(takeLine())).toEqual({ kind: "take" });
  expect(JSON.parse(giveLine(null))).toEqual({ kind: "give" });
  expect(JSON.parse(giveLine(7))).toEqual({ kind: "give", ask: 7 });
  expect(JSON.parse(wheelLine({ x: 1, y: 2 }, 0, 30))).toEqual({
    kind: "wheel",
    x: 1,
    y: 2,
    dx: 0,
    dy: 30,
  });
  expect(keyLines("Enter").map((line) => JSON.parse(line))[0]).toEqual({
    kind: "key",
    event: "down",
    key: "Enter",
    code: 13,
    text: "\r",
  });
  expect(JSON.parse(pickLine(2))).toEqual({ kind: "pick", value: 2 });
  expect(JSON.parse(pickCancelLine())).toEqual({ kind: "pick", cancel: true });
  expect(JSON.parse(answerLine(true, "Yuno"))).toEqual({
    kind: "pick",
    accept: true,
    text: "Yuno",
  });
  expect(JSON.parse(answerLine(false, null))).toEqual({
    kind: "pick",
    accept: false,
  });
});
