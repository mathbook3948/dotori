import type { VaultItem } from "../link/link";
import { vault } from ".";

export function removeItem(shown: VaultItem) {
  if (shown.kind === "secret") {
    vault.forgetSecret(shown.id, shown.name);
  } else {
    vault.unlinkSite(shown.id);
  }
}
