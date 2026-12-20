import { getLinkingURL } from "expo-linking";
import { FAKE_PC, fakePairing } from "./fake";

const FIRST_RUN = "first";
const TALK = "say";

function asked(): URLSearchParams {
  const url = getLinkingURL();
  return url === null ? new URLSearchParams() : new URL(url).searchParams;
}

const params = asked();

export const sampling = true;

export const pairing = fakePairing(
  params.has(FIRST_RUN) ? null : FAKE_PC,
  params.getAll(TALK),
);
