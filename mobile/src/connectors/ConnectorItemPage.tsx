import { useLocalSearchParams, useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { iconOf } from "../entries/filter";
import { FormHead, FormScroll } from "../entries/Form";
import type { ConnectorItem } from "../link/link";
import { ItemPage } from "../page/ItemPage";
import { words } from "../words";
import { Editor } from "./ConnectorEditor";
import { removeItem } from "./remove";
import { ConnectorsPane } from "./ConnectorsPane";
import { connectors } from ".";
import { useWide } from "../room";

function underOf(item: ConnectorItem): string {
  if (item.kind === "mcp") {
    return item.location;
  }
  return item.kind === "script" ? item.hosts : "";
}

export function ConnectorItemPage() {
  const { id = "" } = useLocalSearchParams<{ id?: string }>();
  return useWide() ? <ConnectorsPane initialOpen={id} /> : <Narrow />;
}

function Narrow() {
  const router = useRouter();
  const { id: paramId = "" } = useLocalSearchParams<{ id?: string }>();
  const { list, icons, opened, saving } = useSyncExternalStore(
    connectors.subscribe,
    connectors.snapshot,
  );
  const id = opened ?? paramId;
  const item = list?.items.find((entry) => entry.id === id) ?? null;
  const note = list?.note?.item === id ? list.note : null;

  return (
    <ItemPage
      testID="connector-item-page"
      form
      title={item === null ? words.partConnectors : item.name}
      item={item}
      gone={{
        testID: "connector-gone",
        said: words.connectorGone,
        now: list !== null && item === null,
      }}
      removing={{
        testID: "connector-remove",
        label: words.connectorRemove,
        ask: "removeConnector",
        run: removeItem,
      }}
      render={(shown, flat, away) => (
        <FormScroll flat={flat}>
          <FormHead
            of="connector"
            icon={shown.kind === "mcp" ? iconOf(icons, shown.icon) : null}
            title={shown.name}
            under={underOf(shown)}
          />
          <Editor
            list={list}
            item={shown}
            note={note}
            busy={saving === shown.id}
            away={away}
            onDone={() => router.back()}
          />
        </FormScroll>
      )}
    />
  );
}
