import {
  addNotificationResponseReceivedListener,
  dismissAllNotificationsAsync,
  dismissNotificationAsync,
  getExpoPushTokenAsync,
  getLastNotificationResponseAsync,
  requestPermissionsAsync,
  setNotificationHandler,
  type NotificationResponse,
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

function tagOf(response: NotificationResponse): string {
  const data = response.notification.request.content.data;
  const fromData =
    typeof data === "object" && data !== null && "tag" in data
      ? data["tag"]
      : null;
  return typeof fromData === "string"
    ? fromData
    : response.notification.request.identifier;
}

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
  tapped: (listener) => {
    let active = true;
    let lastId: string | null = null;
    const handle = (response: NotificationResponse) => {
      const id = response.notification.request.identifier;
      if (id === lastId) {
        return;
      }
      lastId = id;
      listener(tagOf(response));
    };
    const sub = addNotificationResponseReceivedListener(handle);
    void getLastNotificationResponseAsync()
      .then((response) => {
        if (active && response !== null) {
          handle(response);
        }
      })
      .catch(() => {});
    return {
      remove() {
        active = false;
        sub.remove();
      },
    };
  },
  openChat: (topic) => {
    router.navigate("/");
    chat.openTopic(topic);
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
