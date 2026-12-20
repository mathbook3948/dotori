import { useRef, type ReactNode } from "react";
import type { LayoutChangeEvent } from "react-native";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { FLIGHT_MS } from "./look";

export type Seen = {
  readonly at: (top: number) => void;
  readonly from: number | null;
};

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

export function Flying({
  seen,
  children,
}: {
  readonly seen: Seen;
  readonly children: ReactNode;
}) {
  const flown = useRef(false);
  const lift = useSharedValue(0);
  const shown = useSharedValue(seen.from === null ? 1 : 0);
  const flight = useAnimatedStyle(() => ({
    opacity: shown.get(),
    transform: [{ translateY: lift.get() }],
  }));

  function laid(event: LayoutChangeEvent) {
    const target = measurable(event);
    if (target === null) {
      return;
    }
    target.measureInWindow((_left: number, top: number) => {
      seen.at(top);
      if (flown.current) {
        return;
      }
      flown.current = true;
      if (seen.from !== null) {
        lift.set(seen.from - top);
        lift.set(
          withTiming(0, {
            duration: FLIGHT_MS,
            easing: Easing.out(Easing.cubic),
          }),
        );
      }
      shown.set(1);
    });
  }

  return (
    <Animated.View onLayout={laid} style={flight}>
      {children}
    </Animated.View>
  );
}
