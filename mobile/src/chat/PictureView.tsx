import { Ionicons } from "@expo/vector-icons";
import { useRef, useState, type ComponentRef, type RefObject } from "react";
import { Image, Pressable, View, type LayoutChangeEvent } from "react-native";
import {
  GestureDetector,
  useExclusiveGestures,
  usePanGesture,
  usePinchGesture,
  useSimultaneousGestures,
  useTapGesture,
} from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import {
  WHOLE,
  kept,
  panned,
  zoomed,
  type Area,
  type View as Shown,
} from "../browser/touch";
import { Veil } from "../page/Veil";
import { motion, palettes, type Scheme } from "../theme";
import { words } from "../words";
import { Glass } from "./Glass";
import { ICON, moving, type Sheet } from "./look";
import { besideBy, CLOSER, leaves } from "./pictures";
import type { Looked } from "./store";
import { chat } from ".";

const SETTLE = {
  duration: Number.parseInt(motion.follow.duration, 10),
  easing: Easing.out(Easing.cubic),
};

export function PictureView({
  looked,
  styles,
  scheme,
  behind,
}: {
  readonly looked: Looked;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly behind: RefObject<ComponentRef<typeof View> | null>;
}) {
  const picture = looked.pictures[looked.at];
  const view = useRef<Shown>(WHOLE);
  const zoom = useSharedValue(1);
  const shiftX = useSharedValue(0);
  const shiftY = useSharedValue(0);
  const [area, setArea] = useState<Area | null>(null);

  const staged = useAnimatedStyle(() => ({
    transform: [
      { translateX: shiftX.get() },
      { translateY: shiftY.get() },
      { scale: zoom.get() },
    ],
  }));

  function show(next: Shown) {
    view.current = next;
    zoom.set(next.zoom);
    shiftX.set(next.x);
    shiftY.set(next.y);
  }

  function laid(event: LayoutChangeEvent) {
    const { width, height } = event.nativeEvent.layout;
    setArea({ width, height });
    show(kept(view.current, { width, height }));
  }

  const pinch = usePinchGesture({
    runOnJS: true,
    onUpdate(event) {
      if (area !== null) {
        show(
          zoomed(
            view.current,
            { x: event.focalX, y: event.focalY },
            event.scaleChange,
            area,
          ),
        );
      }
    },
  });

  const slide = usePanGesture({
    runOnJS: true,
    onUpdate(event) {
      if (area === null) {
        return;
      }
      if (view.current.zoom > 1) {
        show(
          panned(view.current, { x: event.changeX, y: event.changeY }, area),
        );
      } else {
        shiftY.set(Math.max(0, event.translationY));
      }
    },
    onDeactivate(event) {
      if (view.current.zoom > 1) {
        return;
      }
      const moved = { x: event.translationX, y: event.translationY };
      if (!event.canceled && leaves(moved)) {
        chat.lookAway();
        return;
      }
      shiftY.set(withTiming(0, SETTLE));
      if (event.canceled) {
        return;
      }
      const by = besideBy(moved);
      if (by !== 0) {
        show(WHOLE);
        chat.lookBeside(by);
      }
    },
  });

  const twice = useTapGesture({
    runOnJS: true,
    numberOfTaps: 2,
    onActivate(event) {
      if (area === null) {
        return;
      }
      show(
        view.current.zoom > 1
          ? WHOLE
          : zoomed(WHOLE, { x: event.x, y: event.y }, CLOSER, area),
      );
    },
  });

  const once = useTapGesture({
    runOnJS: true,
    onActivate() {
      chat.lookAway();
    },
  });

  const touch = useExclusiveGestures(
    useSimultaneousGestures(pinch, slide),
    twice,
    once,
  );

  if (picture === undefined) {
    return null;
  }
  return (
    <View testID="picture-view" style={styles.overlay}>
      <Veil behind={behind} />
      <GestureDetector gesture={touch}>
        <View style={styles.pictureRoom} onLayout={laid}>
          <Animated.View style={[styles.pictureStage, staged]}>
            <Animated.View style={[styles.pictureWhole, moving.menu]}>
              <Image
                testID="picture"
                accessibilityLabel={picture.name}
                source={{ uri: picture.uri }}
                resizeMode="contain"
                style={styles.pictureWhole}
              />
            </Animated.View>
          </Animated.View>
        </View>
      </GestureDetector>
      <View style={styles.pictureClose}>
        <Glass styles={styles} scheme={scheme} shape="roundButton" interactive>
          <Pressable
            testID="picture-close"
            accessibilityRole="button"
            accessibilityLabel={words.close}
            onPress={chat.lookAway}
            style={styles.roundPress}
          >
            <Ionicons name="close" size={ICON} color={palettes[scheme].text} />
          </Pressable>
        </Glass>
      </View>
    </View>
  );
}
