import {
  AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY,
  getItem,
  setItem,
  type SecureStoreOptions,
} from "expo-secure-store";
import type { Shelf } from "./shelving";

const KEPT: SecureStoreOptions = {
  keychainService: "dotori.speech",
  keychainAccessible: AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY,
};

const LANGUAGE = "language";

export const shelf: Shelf = {
  read: () => getItem(LANGUAGE, KEPT),
  write: (code) => setItem(LANGUAGE, code, KEPT),
};
