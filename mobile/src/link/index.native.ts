import { deviceName, modelName } from "expo-device";
import { getLinkingURL, parse } from "expo-linking";
import { LogBox, Platform, Settings } from "react-native";
import { blocks, join, newDevice, newSeal, open } from "dotori-link";
import { FAKE_PC, fakePairing, type FakePc } from "./fake";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

const SAMPLED = "sample";
const SAMPLE_ARGUMENT = "dotoriSample";
const TALK = "say";
const QUIET = "quiet";
const BARE = "bare";
const AWAY = "away";
const LATER = "later";
const ROUTE = "route";

function launchedWith(): string | null {
  const argument: unknown =
    Platform.OS === "ios" ? Settings.get(SAMPLE_ARGUMENT) : null;
  return typeof argument === "string" ? argument : getLinkingURL();
}

type Sampled = {
  readonly talk: readonly string[];
  readonly pc: FakePc;
  readonly route: string | null;
};

function sampled(): Sampled | null {
  const url = __DEV__ ? launchedWith() : null;
  const asked = url === null ? null : parse(url).queryParams;
  if (asked === null || asked[SAMPLED] === undefined) {
    return null;
  }
  const talk = asked[TALK];
  const route = asked[ROUTE];
  return {
    talk: talk === undefined ? [] : [talk].flat(),
    pc: {
      quiet: asked[QUIET] !== undefined,
      bare: asked[BARE] !== undefined,
      away: asked[AWAY] !== undefined,
      later: typeof asked[LATER] === "string" ? asked[LATER] : null,
    },
    route: typeof route === "string" ? route : null,
  };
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
    : fakePairing(FAKE_PC, sample.talk, sample.pc);

export const sampledRoute = sample?.route ?? null;
