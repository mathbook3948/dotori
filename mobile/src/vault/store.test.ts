import { expect, test } from "bun:test";
import type { Link, LinkEvent, VaultList } from "../link/link";
import { shownVault, typedHosts } from "./filter";
import { vaultStore } from "./store";

function harness() {
  let receive: ((event: LinkEvent) => void) | null = null;
  const sent: string[] = [];
  const link: Link = {
    open(listener) {
      receive = listener;
      return () => {
        receive = null;
      };
    },
    say: () => false,
    decide: () => false,
    retry: () => false,
    stopJob: () => false,
    readFile: () => false,
    answerForm: () => false,
    watchScreen: () => false,
    nextFrame: () => false,
    toScreen: () => false,
    glance: () => false,
    find: () => false,
    past: () => false,
    routines: () => false,
    turnRoutine: () => false,
    removeRoutine: () => false,
    skills: () => false,
    skill: () => false,
    removeSkill: () => false,
    memory: () => false,
    fact: () => false,
    forgetFact: () => false,
    splitFact: () => false,
    usage: () => false,
    settings: () => false,
    setSetting: () => false,
    vault() {
      sent.push("vault");
      return true;
    },
    changeSecret(name, hosts, value) {
      sent.push(`changeSecret:${name}:${hosts.join(",")}:${value}`);
      return true;
    },
    forgetSecret(name) {
      sent.push(`forgetSecret:${name}`);
      return true;
    },
    changeSite(name, site, id, password, trusted) {
      sent.push(
        `changeSite:${name}:${site}:${id}:${password}:${String(trusted)}`,
      );
      return true;
    },
    unlinkSite(name) {
      sent.push(`unlinkSite:${name}`);
      return true;
    },
    connectors: () => false,
    addConnector: () => false,
    changeConnector: () => false,
    removeConnector: () => false,
    setScriptConnectorAsk: () => false,
    removeScriptConnector: () => false,
    watched: () => false,
    notices: () => false,
    recall: () => false,
    openTopic: () => false,
    addTopic: () => false,
    removeTopic: () => false,
    instructTopic: () => false,
    arrangeTopics: () => false,
    close: () => {},
  };
  return {
    link,
    sent,
    emit(event: LinkEvent) {
      receive?.(event);
    },
  };
}

const SAMPLE: VaultList = {
  about: "Encrypted",
  items: [
    {
      kind: "secret",
      id: "secret:bank",
      name: "bank",
      hosts: ["api.bank.example.com"],
      label: "Token",
      detail: "Sent only to these hosts",
    },
    {
      kind: "site",
      id: "site:https://github.com#1",
      site: "GitHub",
      host: "github.com",
      username: "alice",
      account: "alice",
      detail: "Asks",
      trusted: false,
      canTrust: true,
    },
  ],
  empty: "Empty",
  noMatch: "No matches",
  note: null,
};

test("vault store requests list on subscribe, merges icons, and runs onSaved only when accepted", () => {
  const { link, sent, emit } = harness();
  const store = vaultStore(link);
  const stop = store.subscribe(() => {});
  expect(sent).toEqual(["vault"]);

  emit({
    kind: "siteIcons",
    icons: [{ site: "github.com", picture: "AAAA", reading: false }],
  });
  emit({ kind: "vault", list: SAMPLE });
  expect(store.snapshot().list?.items.length).toBe(2);
  expect(store.snapshot().icons.get("github.com")?.picture).toBe("AAAA");

  let saved = 0;
  store.changeSite("site:https://github.com#1", "", "alice", "", true, () => {
    saved += 1;
  });
  expect(store.snapshot().saving).toBe("site:https://github.com#1");

  emit({
    kind: "vault",
    list: {
      ...SAMPLE,
      note: {
        item: "site:https://github.com#1",
        field: "label",
        text: "Enter a name.",
      },
    },
  });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBeNull();
  expect(store.snapshot().list?.note?.field).toBe("label");

  store.open("secret:bank");
  expect(store.snapshot().opened).toBe("secret:bank");
  expect(store.snapshot().list?.note).toBeNull();

  store.open("site:https://github.com#1");
  expect(store.snapshot().opened).toBe("site:https://github.com#1");

  store.changeSite(
    "site:https://github.com#1",
    "GitHub Work",
    "alice",
    "",
    true,
    () => {
      saved += 1;
    },
  );
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(1);

  store.unlinkSite("site:https://github.com#1");
  expect(store.snapshot().list?.items.length).toBe(1);

  const countBeforeRefresh = sent.length;
  store.refresh();
  expect(sent.slice(countBeforeRefresh)).toEqual(["vault"]);

  stop();
  const countAfterStop = sent.length;
  store.refresh();
  expect(sent.length).toBe(countAfterStop);
});

const SITE = "site:https://github.com#1";
const REFUSED: VaultList = {
  ...SAMPLE,
  note: { item: SITE, field: "label", text: "Enter a name." },
};

test("the answer to a refresh asked before a save neither saves it nor hides why it was refused", () => {
  const { link, emit } = harness();
  const store = vaultStore(link);
  store.subscribe(() => {});
  store.refresh();
  let saved = 0;
  store.changeSite(SITE, "", "alice", "", true, () => {
    saved += 1;
  });

  emit({ kind: "vault", list: SAMPLE });
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBe(SITE);

  store.refresh();
  emit({ kind: "vault", list: REFUSED });
  expect(saved).toBe(0);
  expect(store.snapshot().saving).toBeNull();
  emit({ kind: "vault", list: SAMPLE });
  expect(store.snapshot().list?.note?.field).toBe("label");
});

test("the answer to a save left behind does not stand for the one after it", () => {
  const { link, emit } = harness();
  const store = vaultStore(link);
  store.subscribe(() => {});
  emit({ kind: "vault", list: SAMPLE });
  const saved: string[] = [];
  store.changeSite(SITE, "Left", "alice", "", true, () => {
    saved.push("left");
  });
  store.cancelPending();
  store.changeSite(SITE, "", "alice", "", true, () => {
    saved.push("next");
  });

  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toEqual([]);
  expect(store.snapshot().saving).toBe(SITE);
  emit({ kind: "vault", list: REFUSED });
  expect(saved).toEqual([]);
  expect(store.snapshot().list?.note?.field).toBe("label");
});

test("a save the line dropped is no longer waited for once the line is back", () => {
  const { link, emit } = harness();
  const store = vaultStore(link);
  store.subscribe(() => {});
  emit({ kind: "vault", list: SAMPLE });
  let saved = 0;
  store.changeSite(SITE, "Work", "alice", "", true, () => {
    saved += 1;
  });
  emit({ kind: "again" });
  expect(store.snapshot().saving).toBeNull();
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(0);
  store.changeSite(SITE, "Work", "alice", "", true, () => {
    saved += 1;
  });
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(1);
});

test("a save the PC failed to answer is no longer waited for, and the list is asked for again", () => {
  const { link, sent, emit } = harness();
  const store = vaultStore(link);
  store.subscribe(() => {});
  emit({ kind: "vault", list: SAMPLE });
  let saved = 0;
  store.changeSite(SITE, "Work", "alice", "", true, () => {
    saved += 1;
  });
  emit({ kind: "unanswered", page: { page: "connectors" } });
  expect(store.snapshot().saving).toBe(SITE);
  emit({ kind: "unanswered", page: { page: "vault" } });
  expect(store.snapshot().saving).toBeNull();
  expect(sent.at(-1)).toBe("vault");
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(0);
  store.changeSite(SITE, "Work", "alice", "", true, () => {
    saved += 1;
  });
  emit({ kind: "vault", list: SAMPLE });
  expect(saved).toBe(1);
});

test("shownVault matches multi-word queries across names, hosts, and usernames", () => {
  expect(shownVault(SAMPLE.items, "git ali").map((i) => i.id)).toEqual([
    "site:https://github.com#1",
  ]);
  expect(shownVault(SAMPLE.items, "bank.example").map((i) => i.id)).toEqual([
    "secret:bank",
  ]);
  expect(shownVault(SAMPLE.items, "nope")).toEqual([]);
  expect(typedHosts("a.example.com, b.example.com  c.example.com")).toEqual([
    "a.example.com",
    "b.example.com",
    "c.example.com",
  ]);
});
