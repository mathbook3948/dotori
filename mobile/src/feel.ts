import {
  ImpactFeedbackStyle,
  NotificationFeedbackType,
  impactAsync,
  notificationAsync,
  selectionAsync,
} from "expo-haptics";
import { Platform } from "react-native";

const FELT = Platform.OS === "ios" || Platform.OS === "android";

function felt(feeling: () => Promise<void>) {
  if (FELT) {
    feeling().catch(() => undefined);
  }
}

export function tick() {
  felt(selectionAsync);
}

export function lift() {
  felt(() => impactAsync(ImpactFeedbackStyle.Medium));
}

export function tap() {
  felt(() => impactAsync(ImpactFeedbackStyle.Light));
}

export function done() {
  felt(() => notificationAsync(NotificationFeedbackType.Success));
}
