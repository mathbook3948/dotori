import { deviceName, modelName } from "expo-device";
import { blocks, join, newDevice, newSeal, open } from "dotori-link";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

export const pairing = rustPairing(
  { newDevice, join, open, blocks, newSeal },
  secureVault,
  deviceName ?? modelName ?? "Phone",
);
