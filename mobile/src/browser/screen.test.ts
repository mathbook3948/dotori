import { expect, test } from "bun:test";
import {
  allowLine,
  askLaterLine,
  authLine,
  cardLaterLine,
  pressLine,
  screenSaid,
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
        realm: "",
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
      login: { id: 2, site: "intra.example.com", realm: null, again: true },
      card: null,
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
