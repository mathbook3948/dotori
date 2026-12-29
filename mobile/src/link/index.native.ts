import { deviceName, modelName } from "expo-device";
import { getLinkingURL } from "expo-linking";
import { LogBox, Platform, Settings } from "react-native";
import {
  blocks,
  join,
  newDevice,
  newSeal,
  open,
  openWords,
  sealWords,
  typed,
} from "dotori-link";
import { FAKE_PC, fakePairing, type FakePc } from "./fake";
import { fileDrawer } from "./files";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

const SAMPLED = "sample";
const SAMPLE_ARGUMENT = "dotoriSample";
const TALK = "say";
const QUIET = "quiet";
const BARE = "bare";
const AWAY = "away";
const REMOVED = "removed";
const LATER = "later";
const BACKLOG = "backlog";
const MORE = "more";
const SILENT = "silent";
const DROPS = "drops";
const GROWS = "grows";
const CHANNELS = "channels";
const KEEPS = "keeps";
const HOPS = "hops";
const ROUTE = "route";
const PLACES = "places";
const FACT = "fact";

function launchedWith(): string | null {
  const argument: unknown =
    Platform.OS === "ios" ? Settings.get(SAMPLE_ARGUMENT) : null;
  return typeof argument === "string" ? argument : getLinkingURL();
}

function everyPair(url: string): readonly (readonly [string, string])[] {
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

type Sampled = {
  readonly talk: readonly string[];
  readonly pc: FakePc;
  readonly route: string | null;
  readonly places: boolean;
  readonly fact: string | null;
};

function sampled(): Sampled | null {
  const url = __DEV__ ? launchedWith() : null;
  const pairs = url === null ? [] : everyPair(url);
  if (!pairs.some(([key]) => key === SAMPLED)) {
    return null;
  }
  const first = (key: string): string | null =>
    pairs.find(([name]) => name === key)?.[1] ?? null;
  const has = (key: string): boolean => pairs.some(([name]) => name === key);
  return {
    talk: pairs.filter(([key]) => key === TALK).map(([, value]) => value),
    pc: {
      quiet: has(QUIET),
      bare: has(BARE),
      away: has(AWAY),
      removed: has(REMOVED) ? Number(first(REMOVED)) : null,
      later: first(LATER),
      backlog: Number(first(BACKLOG) ?? 0),
      more: Number(first(MORE) ?? 0),
      silent: has(SILENT),
      drops: has(DROPS) ? Number(first(DROPS)) : null,
      grows: Number(first(GROWS) ?? 0),
      channels: Number(first(CHANNELS) ?? 0),
      keeps: Number(first(KEEPS) ?? 0),
      hops: has(HOPS) ? Number(first(HOPS)) : null,
    },
    route: first(ROUTE),
    places: has(PLACES),
    fact: first(FACT),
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
        { newDevice, join, open, blocks, typed, newSeal, sealWords, openWords },
        secureVault,
        fileDrawer,
        deviceName ?? modelName ?? "Phone",
      )
    : fakePairing(FAKE_PC, sample.talk, sample.pc);

export const sampledRoute = sample?.route ?? null;

export const sampledPlaces = sample?.places ?? false;

export const sampledFact = sample?.fact ?? null;
