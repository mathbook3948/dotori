import { openNotice } from "dotori-link";
import { registerTaskAsync } from "expo-notifications";
import { defineTask } from "expo-task-manager";
import { Platform } from "react-native";
import { secureVault } from "../link/secure";
import { SEAL, sealOf } from "../link/vault";
import { showNotice } from "./show";
import { openedPreview, sealedOf } from "./sealed";

export const SEALED_TASK = "dotori-sealed-notice";

async function opened(payload: unknown) {
  const sealed = sealedOf(payload);
  const seal = sealOf(await secureVault.read(SEAL));
  if (sealed === null || seal === null) {
    return;
  }
  const preview = openedPreview(openNotice(seal, sealed));
  if (preview !== null) {
    await showNotice(preview);
  }
}

if (Platform.OS === "android") {
  defineTask<unknown>(SEALED_TASK, ({ data }) => opened(data));
  void registerTaskAsync(SEALED_TASK).catch(() => {});
}
