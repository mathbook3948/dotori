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
import { stayConnected, stopStaying } from "../../modules/stay";
import { pairing } from "../link";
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

function stays(): boolean {
  const pc = connection.snapshot().pc;
  return (
    Platform.OS === "android" &&
    pc !== null &&
    stayConnected(
      pc.name,
      filled(words.staying, { pc: pc.name }),
      words.stayChannel,
    )
  );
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
  tapped: addNotificationResponseReceivedListener,
  openChat: () => router.navigate("/"),
  paired: {
    subscribe: connection.subscribe,
    snapshot: () => {
      const { phase } = connection.snapshot();
      return phase !== "stuck" && phase !== "unpaired";
    },
  },
  leave: stopStaying,
});
