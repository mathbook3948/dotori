import { expect, test } from "bun:test";
import type { ConnectorList, ConnectorLogin } from "../link/link";
import { quietLink } from "../link/quiet";
import { shortUrl, shownConnectors, shownPresets } from "./filter";
import { connectorsStore } from "./store";
import { ADD_ITEM, cardItem } from "./where";

function harness() {
  const sent: string[] = [];
  const { link, send } = quietLink({
    connectors() {
      sent.push("connectors");
      return true;
    },
    addConnector(input) {
      sent.push(`add:${input.preset ?? "own"}:${input.name}:${input.ask}`);
      return true;
    },
    changeConnector(input) {
      sent.push(`change:${input.was}->${input.name}:${input.ask}`);
      return true;
    },
    connectorLogin(step) {
      sent.push(`login:${step.kind}`);
      return true;
    },
    removeConnector(name) {
      sent.push(`removeMcp:${name}`);
      return true;
    },
    setScriptConnectorAsk(name, ask) {
      sent.push(`scriptAsk:${name}:${ask}`);
      return true;
    },
    removeScriptConnector(name) {
      sent.push(`removeScript:${name}`);
      return true;
    },
  });
  return { link, sent, emit: send };
}

const SAMPLE: ConnectorList = {
  items: [
    {
      kind: "mcp",
      id: "mcp:github",
      name: "github",
      location: "https://api.githubcopilot.com/mcp/",
      byProgram: false,
      address: "https://api.githubcopilot.com/mcp/",
      program: "",
      args: "",
      multiPart: false,
      hasToken: true,
      asksToken: true,
      tokenPage: "https://github.com/settings/personal-access-tokens",
      clientId: "",
      hasClientSecret: false,
      hasLogin: false,
      ask: "changes",
      askLabel: "Data changes",
      icon: "connector:github",
      status: null,
    },
    {
      kind: "script",
      id: "script:ownwork",
      name: "ownwork",
      description: "Leave requests",
      hosts: "work.example.com",
      ask: "auto",
      askLabel: "Automatic",
      status: null,
    },
    {
      kind: "broken",
      id: "broken:old",
      name: "old",
      status: "Couldn't read",
    },
  ],
  presets: [
    {
      id: "zapier",
      title: "Zapier",
      about: "Automations",
      address: "https://mcp.zapier.com/api/mcp/mcp",
      ask: "auto",
      pcOnly: false,
      tokenPage: "https://mcp.zapier.com",
    },
    {
      id: "linear",
      title: "Linear",
      about: "Issues",
      address: "https://mcp.linear.app/mcp",
      ask: "auto",
      pcOnly: true,
      tokenPage: null,
    },
  ],
  mcpAsks: [
    { id: "auto", label: "Automatic" },
    { id: "never", label: "Nothing" },
    { id: "changes", label: "Data changes" },
    { id: "every", label: "Everything" },
  ],
  scriptAsks: [
    { id: "auto", label: "Automatic" },
    { id: "changes", label: "Data changes" },
    { id: "every", label: "Everything" },
  ],
  empty: "No connectors yet.",
  noMatch: "No matches.",
  note: null,
  login: null,
  late: false,
};

test("connectors store subscribes, merges icons, tracks pending saves, and handles removals", () => {
  const { link, sent, emit } = harness();
  const store = connectorsStore(link, () => {});
  const stop = store.subscribe(() => {});
  expect(sent).toEqual(["connectors"]);

  emit({
    kind: "siteIcons",
    icons: [{ site: "connector:github", picture: "AAAA", reading: false }],
  });
  emit({ kind: "connectors", list: SAMPLE });
  expect(store.snapshot().list?.items.length).toBe(3);
  expect(store.snapshot().icons.get("connector:github")?.picture).toBe("AAAA");

  let saved = 0;
  store.addMcp(
    {
      preset: "zapier",
      name: "zapier",
      byProgram: false,
      address: "https://mcp.zapier.com/api/mcp/mcp",
      program: "",
      args: "",
      token: "",
      clientId: "",
      clientSecret: "",
      ask: "auto",
      signsIn: false,
    },
    () => {
      saved += 1;
    },
  );
  expect(store.snapshot().saving).toBe(ADD_ITEM);
  emit({
    kind: "connectors",
    list: {
      ...SAMPLE,
      note: { item: ADD_ITEM, field: "token", text: "Needs token" },
    },
  });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBeNull();
  expect(store.snapshot().list?.note?.field).toBe("token");

  store.openAdd();
  expect(store.snapshot().list?.note).toBeNull();

  store.addMcp(
    {
      preset: "zapier",
      name: "zapier",
      byProgram: false,
      address: "https://mcp.zapier.com/api/mcp/mcp",
      program: "",
      args: "",
      token: "tok",
      clientId: "",
      clientSecret: "",
      ask: "auto",
      signsIn: false,
    },
    () => {
      saved += 1;
    },
  );
  emit({ kind: "connectors", list: SAMPLE });
  expect(saved).toBe(1);

  store.open("mcp:github");
  expect(store.snapshot().opened).toBe("mcp:github");
  store.changeMcp(
    "mcp:github",
    {
      was: "github",
      name: "github",
      byProgram: false,
      address: "https://api.githubcopilot.com/mcp/",
      program: "",
      args: "",
      token: "",
      clientId: "",
      clientSecret: "",
      ask: "every",
      signsIn: false,
    },
    () => {
      saved += 1;
    },
  );
  expect(store.snapshot().saving).toBe("mcp:github");
  store.cancelPending();
  expect(store.snapshot().saving).toBeNull();
  emit({ kind: "connectors", list: SAMPLE });
  expect(saved).toBe(1);

  store.setScriptAsk("script:ownwork", "ownwork", "every");
  expect(store.snapshot().saving).toBe("script:ownwork");
  emit({ kind: "connectors", list: SAMPLE });
  expect(store.snapshot().saving).toBeNull();

  store.removeMcp("mcp:github", "github");
  expect(store.snapshot().list?.items.length).toBe(2);
  expect(store.snapshot().opened).toBeNull();

  store.removeScript("script:ownwork", "ownwork");
  expect(store.snapshot().list?.items.length).toBe(1);

  emit({ kind: "again" });
  expect(sent.at(-1)).toBe("connectors");

  const countBeforeStop = sent.length;
  stop();
  store.refresh();
  expect(sent.length).toBe(countBeforeStop);
});

test("the answer to a refresh asked before a save neither saves it nor hides why it was refused", () => {
  const { link, emit } = harness();
  const store = connectorsStore(link, () => {});
  store.subscribe(() => {});
  store.refresh();
  let saved = 0;
  store.addMcp(
    {
      preset: "zapier",
      name: "zapier",
      byProgram: false,
      address: "https://mcp.zapier.com/api/mcp/mcp",
      program: "",
      args: "",
      token: "",
      clientId: "",
      clientSecret: "",
      ask: "auto",
      signsIn: false,
    },
    () => {
      saved += 1;
    },
  );

  emit({ kind: "connectors", list: SAMPLE });
  emit({ kind: "connectors", list: SAMPLE });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBe(ADD_ITEM);

  store.refresh();
  emit({
    kind: "connectors",
    list: {
      ...SAMPLE,
      note: { item: ADD_ITEM, field: "token", text: "Needs token" },
    },
  });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBeNull();
  emit({ kind: "connectors", list: SAMPLE });
  expect(store.snapshot().list?.note?.field).toBe("token");
});

test("a change the PC failed to answer asks for the list again, and a failed refresh does not", () => {
  const { link, sent, emit } = harness();
  const store = connectorsStore(link, () => {});
  store.subscribe(() => {});
  emit({ kind: "connectors", list: SAMPLE });
  store.removeMcp("mcp:github", "github");
  const asked = sent.length;
  emit({ kind: "unanswered", page: { page: "connectors" } });
  expect(sent.length).toBe(asked + 1);
  emit({ kind: "unanswered", page: { page: "connectors" } });
  expect(sent.length).toBe(asked + 1);
});

test("shownConnectors and shownPresets filter multi-word queries and shortUrl formats https URLs", () => {
  expect(shownConnectors(SAMPLE.items, "git data").map((i) => i.id)).toEqual([
    "mcp:github",
  ]);
  expect(shownConnectors(SAMPLE.items, "leave work").map((i) => i.id)).toEqual([
    "script:ownwork",
  ]);
  expect(shownConnectors(SAMPLE.items, "old read").map((i) => i.id)).toEqual([
    "broken:old",
  ]);
  expect(shownConnectors(SAMPLE.items, "nope")).toEqual([]);
  expect(shownPresets(SAMPLE.presets, "auto zap").map((p) => p.id)).toEqual([
    "zapier",
  ]);
  expect(shortUrl("https://mcp.zapier.com/")).toBe("mcp.zapier.com");
});

const SIGNING: ConnectorLogin = {
  item: ADD_ITEM,
  fromForm: true,
  going: true,
  said: "Checking",
  alarm: false,
  url: "",
  shown: "",
  asksClient: false,
};

const NOTION = {
  preset: "notion",
  name: "notion",
  byProgram: false,
  address: "https://mcp.notion.com/mcp",
  program: "",
  args: "",
  token: "",
  clientId: "",
  clientSecret: "",
  ask: "auto",
  signsIn: true,
};

test("a connector that signs in first is saved once the sign-in ends well", () => {
  const { link, emit } = harness();
  const pages: string[] = [];
  const store = connectorsStore(link, (url) => pages.push(url));
  store.subscribe(() => {});
  const heard = (login: ConnectorLogin | null, late: boolean) =>
    emit({ kind: "connectors", list: { ...SAMPLE, login, late } });
  heard(null, false);
  let saved = 0;
  store.addMcp(NOTION, () => {
    saved += 1;
  });
  heard(SIGNING, false);
  expect([saved, store.snapshot().saving]).toEqual([0, ADD_ITEM]);
  const url = "https://login.example.com/authorize";
  heard({ ...SIGNING, url }, true);
  heard({ ...SIGNING, url }, true);
  expect(pages).toEqual([url]);
  heard(null, true);
  expect([saved, store.snapshot().saving]).toEqual([1, null]);
});

test("a sign-in that fails or is given up saves nothing", () => {
  const { link, sent, emit } = harness();
  const store = connectorsStore(link, () => {});
  store.subscribe(() => {});
  const heard = (login: ConnectorLogin | null, late: boolean) =>
    emit({ kind: "connectors", list: { ...SAMPLE, login, late } });
  heard(null, false);
  let saved = 0;
  const add = () =>
    store.addMcp(NOTION, () => {
      saved += 1;
    });
  add();
  heard(SIGNING, false);
  heard({ ...SIGNING, going: false, alarm: true }, true);
  expect([saved, store.snapshot().saving]).toEqual([0, null]);
  add();
  heard(SIGNING, false);
  store.login({ kind: "cancel" });
  heard(null, false);
  expect([saved, store.snapshot().saving]).toEqual([0, null]);
  heard({ ...SIGNING, going: false }, true);
  store.openAdd();
  expect(sent.filter((said) => said === "login:cancel").length).toBe(2);
});

test("a card's sign-in opens its page once", () => {
  const { link, emit } = harness();
  const pages: string[] = [];
  const store = connectorsStore(link, (url) => pages.push(url));
  store.subscribe(() => {});
  store.login({ kind: "card", id: 5 });
  const url = "https://login.example.com/authorize";
  const login = { ...SIGNING, item: cardItem(5), url };
  const other = { ...login, item: "mcp:notion" };
  emit({
    kind: "connectors",
    list: { ...SAMPLE, login: other, late: false },
  });
  expect(pages).toEqual([]);
  emit({ kind: "connectors", list: { ...SAMPLE, login, late: false } });
  emit({ kind: "connectors", list: { ...SAMPLE, login, late: true } });
  expect(pages).toEqual([url]);
});
