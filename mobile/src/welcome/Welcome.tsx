import { useRouter } from "expo-router";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
} from "react";
import { View, useWindowDimensions } from "react-native";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { Character } from "../character/Character";
import { welcoming } from "../pc";
import { HOME } from "../pc/code";
import type { Step } from "../pc/store";
import { liftSplash } from "../splash";
import { useWide } from "../room";
import { palettes, spacing, useScheme } from "../theme";
import { FaceSlot } from "./Flying";
import { Greeting } from "./Greeting";
import { Joining } from "./Joining";
import { face, FACE, FLIGHT_MS, sheets } from "./look";
import { moving } from "./motion";

const FLIGHT = {
  duration: FLIGHT_MS,
  easing: Easing.bezier(0.45, 0, 0.2, 1.18),
};

const HOP = spacing.xl;

const LANDING = 1.2;

export function Welcome() {
  const step = useSyncExternalStore(welcoming.subscribe, welcoming.snapshot);
  const { width, height } = useWindowDimensions();
  const wide = useWide();
  const room = { id: wide ? `${String(width)}|${String(height)}` : "narrow" };
  const scheme = useScheme();
  const styles = sheets[scheme];
  const [again, setAgain] = useState(false);
  const root = useRef<ComponentRef<typeof View>>(null);
  const placed = useRef(false);
  const slotTop = useRef(0);
  const scrolled = useRef(0);
  const placedFor = useRef<Step | null>(null);
  const fromLeft = useSharedValue(0);
  const fromTop = useSharedValue(0);
  const toLeft = useSharedValue(0);
  const toTop = useSharedValue(0);
  const flown = useSharedValue(1);
  const shown = useSharedValue(0);
  const carried = useAnimatedStyle(() => {
    const p = flown.get();
    const along = Math.min(p, 1);
    const landed = Math.max(p - 1, 0) * LANDING;
    return {
      opacity: shown.get(),
      transform: [
        { translateX: fromLeft.get() + (toLeft.get() - fromLeft.get()) * p },
        {
          translateY:
            fromTop.get() +
            (toTop.get() - fromTop.get()) * p -
            HOP * Math.sin(Math.PI * along),
        },
        { scaleX: 1 + landed },
        { scaleY: 1 - landed },
      ],
    };
  });

  function place(slotLeft: number, slotWindowTop: number) {
    const stepped = placedFor.current !== step;
    if (stepped) {
      placedFor.current = step;
      scrolled.current = 0;
    }
    root.current?.measureInWindow((rootLeft, rootTop) => {
      const x = slotLeft - rootLeft;
      const y = slotWindowTop - rootTop;
      slotTop.current = y + scrolled.current;
      if (placed.current && (stepped || !wide)) {
        const p = flown.get();
        fromLeft.set(fromLeft.get() + (toLeft.get() - fromLeft.get()) * p);
        fromTop.set(
          fromTop.get() +
            (toTop.get() - fromTop.get()) * p -
            HOP * Math.sin(Math.PI * Math.min(p, 1)),
        );
        toLeft.set(x);
        toTop.set(y);
        flown.set(0);
        flown.set(withTiming(1, FLIGHT));
        return;
      }
      placed.current = true;
      fromLeft.set(x);
      fromTop.set(y);
      toLeft.set(x);
      toTop.set(y);
      flown.set(1);
      shown.set(1);
    });
  }

  function scroll(by: number) {
    scrolled.current = by;
    toTop.set(slotTop.current - by);
    fromTop.set(slotTop.current - by);
  }

  function leave(to: Step) {
    setAgain(true);
    welcoming.go(to);
  }

  const greeting = step === "greeting";

  return (
    <View ref={root} style={styles.screen} onLayout={liftSplash}>
      {greeting ? (
        <Greeting
          again={again}
          onScroll={scroll}
          onStart={() => leave("joining")}
        >
          <FaceSlot key={room.id} onPlace={place} />
        </Greeting>
      ) : (
        <Joining onBack={() => leave("greeting")}>
          <FaceSlot key={room.id} onPlace={place} />
        </Joining>
      )}
      <Animated.View
        testID="carried-face"
        pointerEvents="none"
        style={[styles.carried, carried]}
      >
        <Animated.View style={again || !greeting ? null : moving.face}>
          <Character
            side={FACE}
            ground={palettes[scheme].canvas}
            scheme={scheme}
            moving={face}
          />
        </Animated.View>
      </Animated.View>
    </View>
  );
}

export function Connecting() {
  const router = useRouter();
  const scheme = useScheme();

  function back() {
    if (router.canGoBack()) {
      router.back();
    } else {
      router.dismissTo(HOME);
    }
  }

  return (
    <Joining onBack={back}>
      <Character
        side={FACE}
        ground={palettes[scheme].canvas}
        scheme={scheme}
        moving={face}
      />
    </Joining>
  );
}
