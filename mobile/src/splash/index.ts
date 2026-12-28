import { hide, preventAutoHideAsync } from "expo-splash-screen";

void preventAutoHideAsync().catch(() => {});

let lifted = false;

export function liftSplash() {
  if (!lifted) {
    lifted = true;
    hide();
  }
}
