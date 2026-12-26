import {
  addNotificationResponseReceivedListener,
  dismissAllNotificationsAsync,
  dismissNotificationAsync,
  getExpoPushTokenAsync,
  requestPermissionsAsync,
  setNotificationHandler,
} from "expo-notifications";
import { router } from "expo-router";
import { AppState, Platform } from "react-native";
import { isStaying, stayConnected, stopStaying } from "../../modules/stay";
import { chat } from "../chat";
import { pairing, sampling } from "../link";
import type { Seat } from "../link/link";
import { connection } from "../pc";
import { filled, words } from "../words";
import { showNotice } from "./show";
import { noticesStore, type Shelf } from "./store";

const shelf: Shelf = {
  show: (preview) => void showNotice(preview).catch(() => {}),
  take: (tag) => void dismissNotificationAsync(tag).catch(() => {}),
  takeAll: () => void dismissAllNotificationsAsync().catch(() => {}),
};

async function seat(): Promise<Seat | null> {
  if (sampling) {
    return null;
  }
  const asked = await requestPermissionsAsync();
  if (!asked.granted) {
    return null;
  }
  const address = await getExpoPushTokenAsync();
  return {
    address: address.data,
    seal: await pairing.seal(),
    pusher: Platform.OS === "ios" ? "apple" : "google",
  };
}

function stays(front: boolean): boolean {
  const pc = connection.snapshot().pc;
  if (Platform.OS !== "android" || pc === null) {
    return false;
  }
  return front
    ? stayConnected(
        pc.name,
        filled(words.staying, { pc: pc.name }),
        words.stayChannel,
      )
    : isStaying();
}

setNotificationHandler({
  handleNotification: () =>
    Promise.resolve({
      shouldShowBanner: true,
      shouldShowList: true,
      shouldPlaySound: true,
      shouldSetBadge: false,
    }),
});

export const notices = noticesStore(connection.link, {
  shelf,
  seat,
  stays,
  appState: AppState,
  tapped: (listener) =>
    addNotificationResponseReceivedListener((response) => {
      const data = response.notification.request.content.data;
      const fromData =
        typeof data === "object" && data !== null && "tag" in data
          ? data["tag"]
          : null;
      const tag =
        typeof fromData === "string"
          ? fromData
          : response.notification.request.identifier;
      listener(tag);
    }),
  openChat: (topic) => {
    router.navigate("/");
    if (chat.snapshot().topic !== topic) {
      chat.openTopic(topic);
    }
  },
  paired: {
    subscribe: connection.subscribe,
    snapshot: () => {
      const { phase } = connection.snapshot();
      return phase !== "stuck" && phase !== "unpaired";
    },
  },
  leave: stopStaying,
});
