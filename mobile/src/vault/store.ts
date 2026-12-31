import { keeper, type ShelfStore } from "../entries/store";
import type { Link, VaultList } from "../link/link";

export type VaultStore = ShelfStore<VaultList> & {
  readonly changeSecret: (
    id: string,
    name: string,
    hosts: readonly string[],
    username: string | null,
    value: string,
    onSaved: () => void,
  ) => void;
  readonly forgetSecret: (id: string, name: string) => void;
  readonly changeSite: (
    id: string,
    site: string,
    username: string,
    password: string,
    trusted: boolean,
    onSaved: () => void,
  ) => void;
  readonly unlinkSite: (id: string) => void;
};

export function vaultStore(link: Link): VaultStore {
  const { shown, saves, drops } = keeper(link, "vault", (event) =>
    event.kind === "vault" ? event.list : null,
  );
  return {
    ...shown,
    changeSecret(id, name, hosts, username, value, onSaved) {
      const went = link.changeSecret(name, hosts, username, value);
      saves(went, id, onSaved);
    },
    forgetSecret(id, name) {
      drops(link.forgetSecret(name), id);
    },
    changeSite(id, site, username, password, trusted, onSaved) {
      const went = link.changeSite(id, site, username, password, trusted);
      saves(went, id, onSaved);
    },
    unlinkSite(id) {
      drops(link.unlinkSite(id), id);
    },
  };
}
