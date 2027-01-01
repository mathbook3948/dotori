import type {
  AddConnectorInput,
  ChangeConnectorInput,
  ConnectorField,
  ConnectorItem,
  ConnectorList,
  ConnectorLogin,
  ConnectorNote,
  SettingsOption,
} from "./link";
import {
  SAMPLE_CONNECTOR_PRESETS,
  SAMPLE_CONNECTORS,
  SAMPLE_MCP_ASKS,
  SAMPLE_MCP_ASKS_EN,
  SAMPLE_SCRIPT_ASKS,
  SAMPLE_SCRIPT_ASKS_EN,
} from "./sample";

const NAME_SHAPE = /^[a-z0-9_-]{1,32}$/;

function say(en: boolean, koText: string, enText: string): string {
  return en ? enText : koText;
}

function askOptions(en: boolean, script: boolean): readonly SettingsOption[] {
  if (script) {
    return en ? SAMPLE_SCRIPT_ASKS_EN : SAMPLE_SCRIPT_ASKS;
  }
  return en ? SAMPLE_MCP_ASKS_EN : SAMPLE_MCP_ASKS;
}

function askLabelFor(ask: string, en: boolean, script: boolean): string {
  const options = askOptions(en, script);
  return options.find((option) => option.id === ask)?.label ?? ask;
}

function addressFits(address: string): boolean {
  const lowered = address.toLowerCase();
  if (lowered.startsWith("https://")) {
    return address.length > "https://".length;
  }
  if (lowered.startsWith("http://")) {
    return address.length > "http://".length;
  }
  return false;
}

function locationOf(
  byProgram: boolean,
  address: string,
  program: string,
  args: string,
): string {
  if (!byProgram) {
    return address;
  }
  const cleanArgs = args
    .trim()
    .split(/\s+/)
    .filter((part) => part !== "");
  return cleanArgs.length === 0 ? program : `${program} ${cleanArgs.join(" ")}`;
}

function availablePresets(items: readonly ConnectorItem[]) {
  const taken = new Set(items.map((item) => item.name));
  return SAMPLE_CONNECTOR_PRESETS.filter((preset) => !taken.has(preset.id));
}

function refuse(
  list: ConnectorList,
  en: boolean,
  item: string | null,
  field: ConnectorField | null,
  text: string,
): ConnectorList {
  const note: ConnectorNote = { item, field, text };
  return { ...localizedConnectors(list, en), note };
}

export function initialConnectors(bare: boolean): ConnectorList {
  if (bare) {
    return {
      ...SAMPLE_CONNECTORS,
      items: [],
      presets: SAMPLE_CONNECTOR_PRESETS,
      note: null,
    };
  }
  return {
    ...SAMPLE_CONNECTORS,
    presets: availablePresets(SAMPLE_CONNECTORS.items),
  };
}

export function localizedConnectors(
  list: ConnectorList,
  en: boolean,
): ConnectorList {
  return {
    ...list,
    mcpAsks: askOptions(en, false),
    scriptAsks: askOptions(en, true),
    empty: say(en, "아직 연결한 커넥터가 없어요", "No connectors yet."),
    noMatch: say(en, "일치하는 항목이 없어요", "No matches."),
    items: list.items.map((item) => {
      if (item.kind === "mcp") {
        return { ...item, askLabel: askLabelFor(item.ask, en, false) };
      }
      if (item.kind === "script") {
        return { ...item, askLabel: askLabelFor(item.ask, en, true) };
      }
      return item;
    }),
  };
}

export function fakeAddConnector(
  list: ConnectorList,
  input: AddConnectorInput,
  en: boolean,
): { readonly kept: ConnectorList; readonly sent: ConnectorList } {
  const name = input.name.trim().toLowerCase();
  const address = input.address.trim();
  const program = input.program.trim();
  const args = input.args.trim();
  const token = input.token.trim();

  if (name === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "name",
        say(en, "이름을 입력해 주세요", "Enter a name."),
      ),
    };
  }
  if (!NAME_SHAPE.test(name)) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "name",
        say(
          en,
          "이름은 영문 소문자, 숫자, -와 _로 32자까지 입력할 수 있어요",
          "Use lowercase letters, digits, - and _ in up to 32 characters.",
        ),
      ),
    };
  }
  if (list.items.some((item) => item.kind === "mcp" && item.name === name)) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "name",
        say(
          en,
          `\`${name}\` 이름은 이미 사용하고 있어요`,
          `\`${name}\` is already used.`,
        ),
      ),
    };
  }
  if (input.byProgram && program === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "where",
        say(
          en,
          "주소나 프로그램을 입력해 주세요",
          "Enter an address or a program.",
        ),
      ),
    };
  }
  if (!input.byProgram && !addressFits(address)) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "where",
        say(
          en,
          "주소는 http://나 https://로 시작해야 해요",
          "The address starts with http:// or https://.",
        ),
      ),
    };
  }
  const preset =
    input.preset === null
      ? undefined
      : SAMPLE_CONNECTOR_PRESETS.find((entry) => entry.id === input.preset);
  if (preset !== undefined && preset.pcOnly && token === "" && !input.signsIn) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        null,
        say(
          en,
          "브라우저 로그인은 PC의 설정 창에서 진행해 주세요",
          "Sign in to this connector from Settings on your PC.",
        ),
      ),
    };
  }
  if (preset !== undefined && !preset.pcOnly && token === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        "add",
        "token",
        say(
          en,
          "이 커넥터를 연결하려면 토큰이 필요해요",
          "This connector needs a token.",
        ),
      ),
    };
  }

  const ask = input.ask === "" ? "never" : input.ask;
  const added: ConnectorItem = {
    kind: "mcp",
    id: `mcp:${name}`,
    name,
    location: locationOf(input.byProgram, address, program, args),
    byProgram: input.byProgram,
    address: input.byProgram ? "" : address,
    program: input.byProgram ? program : "",
    args: input.byProgram ? args : "",
    multiPart: false,
    hasToken: token !== "",
    asksToken: preset === undefined || !preset.pcOnly,
    tokenPage: preset?.tokenPage ?? null,
    clientId: input.clientId,
    hasClientSecret: input.clientSecret !== "",
    hasLogin: input.signsIn && token === "",
    ask,
    askLabel: askLabelFor(ask, en, false),
    icon: null,
    status: null,
  };
  const items = [...list.items, added];
  const next: ConnectorList = {
    ...list,
    items,
    presets: availablePresets(items),
    note: null,
  };
  return { kept: next, sent: localizedConnectors(next, en) };
}

export function fakeChangeConnector(
  list: ConnectorList,
  input: ChangeConnectorInput,
  en: boolean,
): { readonly kept: ConnectorList; readonly sent: ConnectorList } {
  const itemId = `mcp:${input.was}`;
  const old = list.items.find(
    (entry) => entry.kind === "mcp" && entry.name === input.was,
  );
  if (old === undefined || old.kind !== "mcp") {
    return { kept: list, sent: localizedConnectors(list, en) };
  }

  const name = input.name.trim().toLowerCase();
  const address = input.address.trim();
  const program = input.program.trim();
  const args = input.args.trim();
  const token = input.token.trim();
  const clientId = input.clientId.trim();
  const clientSecret = input.clientSecret.trim();

  if (name === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "name",
        say(en, "이름을 입력해 주세요", "Enter a name."),
      ),
    };
  }
  if (!NAME_SHAPE.test(name)) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "name",
        say(
          en,
          "이름은 영문 소문자, 숫자, -와 _로 32자까지 입력할 수 있어요",
          "Use lowercase letters, digits, - and _ in up to 32 characters.",
        ),
      ),
    };
  }
  if (
    name !== input.was &&
    list.items.some((entry) => entry.kind === "mcp" && entry.name === name)
  ) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "name",
        say(
          en,
          `\`${name}\` 이름은 이미 사용하고 있어요`,
          `\`${name}\` is already used.`,
        ),
      ),
    };
  }
  if (!old.multiPart && input.byProgram && program === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "where",
        say(
          en,
          "주소나 프로그램을 입력해 주세요",
          "Enter an address or a program.",
        ),
      ),
    };
  }
  if (!old.multiPart && !input.byProgram && !addressFits(address)) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "where",
        say(
          en,
          "주소는 http://나 https://로 시작해야 해요",
          "The address starts with http:// or https://.",
        ),
      ),
    };
  }
  if (old.clientId !== "" && clientId === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "client",
        say(
          en,
          "이 서버는 미리 등록한 앱으로만 로그인할 수 있어요. 그 앱의 클라이언트 ID를 입력하고 다시 추가해 주세요.",
          "This server signs in only apps registered with it beforehand. Enter that app's client ID and add it again.",
        ),
      ),
    };
  }

  const samePlace =
    old.multiPart ||
    (old.byProgram === input.byProgram &&
      (input.byProgram ? old.program === program : old.address === address));
  const keepsToken = old.hasToken && samePlace;
  const needsToken = old.tokenPage !== null && !keepsToken;
  if (needsToken && token === "") {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        "token",
        say(
          en,
          "이 커넥터를 연결하려면 토큰이 필요해요",
          "This connector needs a token.",
        ),
      ),
    };
  }
  const signsInAgain =
    !samePlace || old.clientId !== clientId || clientSecret !== "";
  if (old.hasLogin && signsInAgain) {
    return {
      kept: list,
      sent: refuse(
        list,
        en,
        itemId,
        null,
        say(
          en,
          "브라우저 로그인은 PC의 설정 창에서 진행해 주세요",
          "Sign in to this connector from Settings on your PC.",
        ),
      ),
    };
  }

  const ask = input.ask === "" ? "never" : input.ask;
  const items = list.items.map((entry) => {
    if (entry.kind !== "mcp" || entry.name !== input.was) {
      return entry;
    }
    const nextByProgram = entry.multiPart ? entry.byProgram : input.byProgram;
    const nextAddress = entry.multiPart
      ? entry.address
      : nextByProgram
        ? ""
        : address;
    const nextProgram = entry.multiPart
      ? entry.program
      : nextByProgram
        ? program
        : "";
    const nextArgs = entry.multiPart ? entry.args : nextByProgram ? args : "";
    return {
      ...entry,
      id: `mcp:${name}`,
      name,
      location: entry.multiPart
        ? entry.location
        : locationOf(nextByProgram, nextAddress, nextProgram, nextArgs),
      byProgram: nextByProgram,
      address: nextAddress,
      program: nextProgram,
      args: nextArgs,
      hasToken: token !== "" || keepsToken,
      clientId,
      hasClientSecret:
        clientSecret !== "" || (entry.hasClientSecret && samePlace),
      ask,
      askLabel: askLabelFor(ask, en, false),
    };
  });
  const next: ConnectorList = {
    ...list,
    items,
    presets: availablePresets(items),
    note: null,
  };
  return { kept: next, sent: localizedConnectors(next, en) };
}

export function fakeRemoveConnector(
  list: ConnectorList,
  name: string,
  en: boolean,
): { readonly kept: ConnectorList; readonly sent: ConnectorList } {
  const items = list.items.filter(
    (entry) => !(entry.kind === "mcp" && entry.name === name),
  );
  const next: ConnectorList = {
    ...list,
    items,
    presets: availablePresets(items),
    note: null,
  };
  return { kept: next, sent: localizedConnectors(next, en) };
}

export function fakeSetScriptAsk(
  list: ConnectorList,
  name: string,
  ask: string,
  en: boolean,
): { readonly kept: ConnectorList; readonly sent: ConnectorList } {
  const valid = askOptions(en, true).some((option) => option.id === ask);
  if (!valid) {
    return {
      kept: list,
      sent: refuse(list, en, `script:${name}`, null, ask),
    };
  }
  const items = list.items.map((entry) =>
    entry.kind === "script" && entry.name === name
      ? { ...entry, ask, askLabel: askLabelFor(ask, en, true) }
      : entry,
  );
  const next: ConnectorList = { ...list, items, note: null };
  return { kept: next, sent: localizedConnectors(next, en) };
}

export function fakeRemoveScriptConnector(
  list: ConnectorList,
  name: string,
  en: boolean,
): { readonly kept: ConnectorList; readonly sent: ConnectorList } {
  const items = list.items.filter(
    (entry) =>
      !(
        (entry.kind === "script" || entry.kind === "broken") &&
        entry.name === name
      ),
  );
  const next: ConnectorList = {
    ...list,
    items,
    presets: availablePresets(items),
    note: null,
  };
  return { kept: next, sent: localizedConnectors(next, en) };
}

const LOGIN_PAGE = "https://login.example.com/authorize?client_id=dotori";
const ENDED_AT = "http://127.0.0.1:";

export function loginGoing(
  item: string,
  fromForm: boolean,
  en: boolean,
): ConnectorLogin {
  return {
    item,
    fromForm,
    going: true,
    said: say(
      en,
      "브라우저에서 로그인을 마쳐 주세요",
      "Finish signing in in your browser.",
    ),
    alarm: false,
    url: LOGIN_PAGE,
    shown: "login.example.com/authorize",
    asksClient: false,
  };
}

export function loginUnfound(login: ConnectorLogin, en: boolean) {
  return {
    ...login,
    alarm: true,
    said: say(
      en,
      "이 로그인에서 열린 주소가 아니에요. 마지막에 열린 주소를 그대로 붙여 넣어 주세요.",
      "That isn't the address this sign-in ended at. Paste the last address the browser opened as it is.",
    ),
  };
}

export function comesBack(address: string): boolean {
  return address.trim().startsWith(ENDED_AT);
}

export function signedIn(list: ConnectorList, item: string): ConnectorList {
  return {
    ...list,
    login: null,
    items: list.items.map((entry) =>
      entry.kind === "mcp" && entry.id === item
        ? { ...entry, hasLogin: true, status: null }
        : entry,
    ),
  };
}
