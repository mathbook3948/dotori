import { deviceName, modelName } from "expo-device";
import { getLinkingURL } from "expo-linking";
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

// expo-linking keeps only the last of repeated keys, so the sample's lines
// are read from the query by hand, each `say` in the order given.
function asked(url: string): readonly (readonly [string, string])[] {
  const query = url.split("?")[1]?.split("#")[0] ?? "";
  return query
    .split("&")
    .filter((pair) => pair !== "")
    .map((pair) => {
      const cut = pair.includes("=") ? pair.indexOf("=") : pair.length;
      return [
        decoded(pair.slice(0, cut)),
        decoded(pair.slice(cut + 1)),
      ] as const;
    });
}

function decoded(part: string): string {
  try {
    return decodeURIComponent(part.replaceAll("+", " "));
  } catch {
    return part;
  }
}

function sampled(): readonly string[] | null {
  const url = __DEV__ ? launchedWith() : null;
  const pairs = url === null ? [] : asked(url);
  if (!pairs.some(([key]) => key === SAMPLED)) {
    return null;
  }
  return pairs.filter(([key]) => key === TALK).map(([, value]) => value);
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
