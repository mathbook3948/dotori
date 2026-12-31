import { useLocalSearchParams, useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { iconOf } from "../entries/filter";
import { FormHead, FormScroll } from "../entries/Form";
import type { VaultItem } from "../link/link";
import { ItemPage } from "../page/ItemPage";
import { useWide } from "../room";
import { words } from "../words";
import { VaultForm } from "./VaultForm";
import { removeItem } from "./remove";
import { VaultPane } from "./VaultPane";
import { vault } from ".";

function titleOf(item: VaultItem): string {
  return item.kind === "secret" ? item.name : item.site;
}

export function VaultItemPage() {
  const { id = "" } = useLocalSearchParams<{ id?: string }>();
  return useWide() ? <VaultPane initialOpen={id} /> : <Narrow />;
}

function Narrow() {
  const router = useRouter();
  const { id: paramId = "" } = useLocalSearchParams<{ id?: string }>();
  const { list, icons, opened, saving } = useSyncExternalStore(
    vault.subscribe,
    vault.snapshot,
  );
  const id = opened ?? paramId;
  const item = list?.items.find((entry) => entry.id === id) ?? null;
  const note = list?.note?.item === id ? list.note : null;
  const secret = item?.kind === "secret";

  return (
    <ItemPage
      testID="vault-item-page"
      form
      title={item === null ? words.partVault : titleOf(item)}
      item={item}
      gone={{
        testID: "vault-gone",
        said: words.vaultGone,
        now: list !== null && item === null,
      }}
      removing={{
        testID: "vault-remove",
        label: secret ? words.vaultForget : words.vaultUnlink,
        ask: secret ? "forgetSecret" : "unlinkSite",
        run: removeItem,
      }}
      render={(shown, flat, away) => (
        <FormScroll flat={flat}>
          <FormHead
            of="vault"
            icon={shown.kind === "site" ? iconOf(icons, shown.host) : null}
            title={titleOf(shown)}
            under={
              shown.kind === "secret"
                ? `${shown.label}, ${shown.detail}`
                : shown.host
            }
          />
          <VaultForm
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
