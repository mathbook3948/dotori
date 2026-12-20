import { getLinkingURL } from "expo-linking";
import { FAKE_PC, fakePairing } from "./fake";

const FIRST_RUN = "first";

function firstRun(): boolean {
  const url = getLinkingURL();
  return url !== null && new URL(url).searchParams.has(FIRST_RUN);
}

export const pairing = fakePairing(firstRun() ? null : FAKE_PC);
