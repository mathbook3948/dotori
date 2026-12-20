import { deviceName, modelName } from "expo-device";
import { getLinkingURL, parse } from "expo-linking";
import { LogBox, Platform, Settings } from "react-native";
import { blocks, join, newDevice, newSeal, open } from "dotori-link";
import { FAKE_PC, fakePairing } from "./fake";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

const SAMPLED = "sample";
const SAMPLE_ARGUMENT = "dotoriSample";
const TALK = "say";

function launchedWith(): string | null {
  const argument: unknown =
    Platform.OS === "ios" ? Settings.get(SAMPLE_ARGUMENT) : null;
  return typeof argument === "string" ? argument : getLinkingURL();
}

function sampled(): readonly string[] | null {
  const url = __DEV__ ? launchedWith() : null;
  const asked = url === null ? null : parse(url).queryParams;
  if (asked === null || asked[SAMPLED] === undefined) {
    return null;
  }
  const talk = asked[TALK];
  return talk === undefined ? [] : [talk].flat();
}

const sample = sampled();

export const sampling = sample !== null;

if (sampling) {
  LogBox.ignoreAllLogs();
}

export const pairing =
  sample === null
    ? rustPairing(
        { newDevice, join, open, blocks, newSeal },
        secureVault,
        deviceName ?? modelName ?? "Phone",
      )
    : fakePairing(FAKE_PC, sample);
