import { useRouter } from "expo-router";
import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
} from "react";
import { View } from "react-native";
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
import { palettes, useScheme } from "../theme";
import { FaceSlot } from "./Flying";
import { Greeting } from "./Greeting";
import { Joining } from "./Joining";
import { face, FACE, FLIGHT_MS, moving, sheets } from "./look";

const FLIGHT = { duration: FLIGHT_MS, easing: Easing.inOut(Easing.cubic) };

export function Welcome() {
  const step = useSyncExternalStore(welcoming.subscribe, welcoming.snapshot);
  const scheme = useScheme();
  const styles = sheets[scheme];
  const [again, setAgain] = useState(false);
  const root = useRef<ComponentRef<typeof View>>(null);
  const placed = useRef(false);
  const slotTop = useRef(0);
  const scrolled = useRef(0);
  const left = useSharedValue(0);
  const top = useSharedValue(0);
  const shown = useSharedValue(0);
  const carried = useAnimatedStyle(() => ({
    opacity: shown.get(),
    transform: [{ translateX: left.get() }, { translateY: top.get() }],
  }));

  function place(slotLeft: number, slotWindowTop: number) {
    root.current?.measureInWindow((rootLeft, rootTop) => {
      const x = slotLeft - rootLeft;
      const y = slotWindowTop - rootTop;
      slotTop.current = y + scrolled.current;
      if (placed.current) {
        left.set(withTiming(x, FLIGHT));
        top.set(withTiming(y, FLIGHT));
        return;
      }
      placed.current = true;
      left.set(x);
      top.set(y);
      shown.set(1);
    });
  }

  function scroll(by: number) {
    scrolled.current = by;
    top.set(slotTop.current - by);
  }

  function leave(to: Step) {
    scrolled.current = 0;
    setAgain(true);
    welcoming.go(to);
  }

  const greeting = step === "greeting";

  return (
    <View ref={root} style={styles.screen}>
      {greeting ? (
        <Greeting
          again={again}
          onScroll={scroll}
          onStart={() => leave("joining")}
        >
          <FaceSlot onPlace={place} />
        </Greeting>
      ) : (
        <Joining onBack={() => leave("greeting")}>
          <FaceSlot onPlace={place} />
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
