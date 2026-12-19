import {
  AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY,
  deleteItemAsync,
  getItemAsync,
  setItemAsync,
  type SecureStoreOptions,
} from "expo-secure-store";
import type { Vault } from "./vault";

const KEPT: SecureStoreOptions = {
  keychainService: "dotori.link",
  keychainAccessible: AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY,
};

export const secureVault: Vault = {
  read: (name) => getItemAsync(name, KEPT),
  write: (name, value) => setItemAsync(name, value, KEPT),
  forget: (name) => deleteItemAsync(name, KEPT),
};
