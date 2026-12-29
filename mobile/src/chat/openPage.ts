import { openURL } from "expo-linking";
import { tick } from "../feel";
import { chat } from ".";

export function openPage(page: string) {
  if (chat.snapshot().held !== null) {
    return;
  }
  tick();
  void openURL(page);
}
