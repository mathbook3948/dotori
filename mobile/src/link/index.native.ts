import { deviceName, modelName } from "expo-device";
import { getLinkingURL, parse } from "expo-linking";
import { blocks, join, newDevice, newSeal, open } from "dotori-link";
import { FAKE_PC, fakePairing } from "./fake";
import { rustPairing } from "./rust";
import { secureVault } from "./secure";

const SAMPLED = "sample";
const TALK = "say";

function sampled(): readonly string[] | null {
  const url = __DEV__ ? getLinkingURL() : null;
  const asked = url === null ? null : parse(url).queryParams;
  if (asked === null || asked[SAMPLED] === undefined) {
    return null;
  }
  const talk = asked[TALK];
  return talk === undefined ? [] : [talk].flat();
}

const sample = sampled();

export const pairing =
  sample === null
    ? rustPairing(
        { newDevice, join, open, blocks, newSeal },
        secureVault,
        deviceName ?? modelName ?? "Phone",
      )
    : fakePairing(FAKE_PC, sample);
