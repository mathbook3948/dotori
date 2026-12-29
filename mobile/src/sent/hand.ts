import { openURL } from "expo-linking";

export const SAVES = true;

async function opened(uri: string): Promise<void> {
  await openURL(uri).catch(() => null);
}

export const open = opened;
export const share = opened;
export const save = opened;
