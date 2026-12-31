import type { ConnectorItem } from "../link/link";
import { connectors } from ".";

export function removeItem(shown: ConnectorItem) {
  if (shown.kind === "mcp") {
    connectors.removeMcp(shown.id, shown.name);
  } else {
    connectors.removeScript(shown.id, shown.name);
  }
}
