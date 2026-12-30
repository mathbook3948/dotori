import { keeper, type ShelfStore } from "../entries/store";
import type {
  AddConnectorInput,
  ChangeConnectorInput,
  ConnectorList,
  Link,
} from "../link/link";
import { ADD_ITEM } from "./where";

export type ConnectorsStore = ShelfStore<ConnectorList> & {
  readonly openAdd: () => void;
  readonly addMcp: (input: AddConnectorInput, onSaved: () => void) => void;
  readonly changeMcp: (
    id: string,
    input: ChangeConnectorInput,
    onSaved: () => void,
  ) => void;
  readonly removeMcp: (id: string, name: string) => void;
  readonly setScriptAsk: (id: string, name: string, ask: string) => void;
  readonly removeScript: (id: string, name: string) => void;
};

export function connectorsStore(link: Link): ConnectorsStore {
  const { shown, leave, saves, drops } = keeper(link, "connectors", (event) =>
    event.kind === "connectors" ? event.list : null,
  );
  return {
    ...shown,
    openAdd: leave,
    addMcp(input, onSaved) {
      saves(link.addConnector(input), ADD_ITEM, onSaved);
    },
    changeMcp(id, input, onSaved) {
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
