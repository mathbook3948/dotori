import {
  AndroidImportance,
  scheduleNotificationAsync,
  setNotificationChannelAsync,
} from "expo-notifications";
import { Platform } from "react-native";
import type { Preview } from "../link/link";
import { words } from "../words";

export const NOTICES = "notices";

const android = Platform.OS === "android";

let channel: Promise<unknown> | null = null;

function ready(): Promise<unknown> {
  channel ??= android
    ? setNotificationChannelAsync(NOTICES, {
        name: words.noticesChannel,
        importance: AndroidImportance.HIGH,
      })
    : Promise.resolve();
  return channel;
}

export async function showNotice(preview: Preview) {
  await ready();
  await scheduleNotificationAsync({
    identifier: preview.tag,
    content: {
      title: preview.title,
      body: preview.body,
      data: { tag: preview.tag },
    },
    trigger: android ? { channelId: NOTICES } : null,
  });
}
