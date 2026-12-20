import type { LayoutChangeEvent } from "react-native";
import { View } from "react-native";
import { sheets } from "./look";
import { useScheme } from "../theme";

export type Place = (left: number, top: number) => void;

type Measurable = {
  readonly measureInWindow: (
    measured: (left: number, top: number) => void,
  ) => void;
};

function measurable(event: LayoutChangeEvent): Measurable | null {
  const found = [
    event.currentTarget,
    Reflect.get(event.nativeEvent, "target"),
  ].find(
    (one): one is Measurable =>
      typeof one === "object" &&
      one !== null &&
      typeof Reflect.get(one, "measureInWindow") === "function",
  );
  return found ?? null;
}

export function FaceSlot({ onPlace }: { readonly onPlace: Place }) {
  const styles = sheets[useScheme()];

  function laid(event: LayoutChangeEvent) {
    measurable(event)?.measureInWindow(onPlace);
  }

  return <View testID="face-slot" onLayout={laid} style={styles.faceSlot} />;
}
