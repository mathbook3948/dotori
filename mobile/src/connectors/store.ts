import { keeper, type ShelfStore } from "../entries/store";
import type {
  AddConnectorInput,
  ChangeConnectorInput,
  ConnectorList,
  Link,
  LinkEvent,
  LoginStep,
} from "../link/link";
import { ADD_ITEM, cardItem } from "./where";

const LOGIN = "login";

export type ConnectorsStore = ShelfStore<ConnectorList> & {
  readonly openAdd: () => void;
  readonly addMcp: (input: AddConnectorInput, onSaved: () => void) => void;
  readonly changeMcp: (
    id: string,
    input: ChangeConnectorInput,
    onSaved: () => void,
  ) => void;
  readonly login: (step: LoginStep) => void;
  readonly removeMcp: (id: string, name: string) => void;
  readonly setScriptAsk: (id: string, name: string, ask: string) => void;
  readonly removeScript: (id: string, name: string) => void;
};

export function connectorsStore(
  link: Link,
  openPage: (url: string) => void,
): ConnectorsStore {
  let opens: string | null = null;
  const { shown, leave, saves, drops } = keeper(link, "connectors", listIn);

  function listIn(event: LinkEvent): ConnectorList | null {
    if (event.kind !== "connectors") {
      return null;
    }
    const { login } = event.list;
    if (
      login !== null &&
      login.item === opens &&
      login.going &&
      login.url !== ""
    ) {
      opens = null;
      openPage(login.url);
    }
    return event.list;
  }

  function step(next: LoginStep) {
    opens = itemOf(next);
    if (next.kind === "cancel") {
      shown.cancelPending();
    }
    const saving = shown.snapshot().saving ?? LOGIN;
    saves(link.connectorLogin(next), saving, null);
  }

  function forgetEnded() {
    const login = shown.snapshot().list?.login ?? null;
    if (login !== null && !login.going) {
      step({ kind: "cancel" });
    }
  }

  return {
    ...shown,
    open(id) {
      forgetEnded();
      shown.open(id);
    },
    openAdd() {
      forgetEnded();
      leave();
    },
    login: step,
    addMcp(input, onSaved) {
      opens = input.signsIn ? ADD_ITEM : null;
      saves(link.addConnector(input), ADD_ITEM, onSaved);
    },
    changeMcp(id, input, onSaved) {
      opens = input.signsIn ? id : null;
      saves(link.changeConnector(input), id, onSaved);
    },
    removeMcp(id, name) {
      drops(link.removeConnector(name), id);
    },
    setScriptAsk(id, name, ask) {
      saves(link.setScriptConnectorAsk(name, ask), id, null);
    },
    removeScript(id, name) {
      drops(link.removeScriptConnector(name), id);
    },
  };
}

function itemOf(step: LoginStep): string | null {
  if (step.kind === "card") {
    return cardItem(step.id);
  }
  return step.kind === "start" ? `mcp:${step.name}` : null;
}
