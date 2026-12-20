import { deviceName, modelName } from "expo-device";
import { blocks, join, newDevice, open } from "dotori-link";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

export const pairing = rustPairing(
  { newDevice, join, open, blocks },
  secureVault,
  deviceName ?? modelName ?? "Phone",
);
