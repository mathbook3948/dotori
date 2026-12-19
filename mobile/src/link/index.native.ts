import { deviceName, modelName } from "expo-device";
import { join, newDevice, open } from "dotori-link";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

export const pairing = rustPairing(
  { newDevice, join, open },
  secureVault,
  deviceName ?? modelName ?? "Phone",
);
