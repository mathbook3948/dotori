import { useRef, useState, type ComponentRef, type RefObject } from "react";
import { Image, View, type LayoutChangeEvent } from "react-native";
import {
  GestureDetector,
  useCompetingGestures,
  useExclusiveGestures,
  usePanGesture,
  usePinchGesture,
  useTapGesture,
} from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import {
  WHOLE,
  kept,
  panned,
  zoomed,
  type Area,
  type View as Shown,
} from "../browser/touch";
import { Veil } from "../page/Veil";
import { motion, type Scheme } from "../theme";
import { words } from "../words";
import { GlassButton } from "./GlassButton";
import type { Sheet } from "./look";
import { moving } from "./motion";
import { CLOSER, dragEnd, dragStart, type Drag } from "./pictures";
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
  const pinching = useRef(false);
  const drag = useRef<Drag>("none");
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
    onActivate() {
      pinching.current = true;
      drag.current = "none";
    },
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
    onDeactivate() {
      pinching.current = false;
    },
  });

  const slide = usePanGesture({
    runOnJS: true,
    maxPointers: 1,
    onActivate() {
      drag.current = dragStart(view.current.zoom, pinching.current);
    },
    onUpdate(event) {
      if (area === null || pinching.current) {
        return;
      }
      if (drag.current === "closer") {
        show(
          panned(view.current, { x: event.changeX, y: event.changeY }, area),
        );
      } else if (drag.current === "rest") {
        shiftY.set(Math.max(0, event.translationY));
      }
    },
    onDeactivate(event) {
      const end = dragEnd(
        drag.current,
        view.current.zoom,
        { x: event.translationX, y: event.translationY },
        event.canceled || pinching.current,
      );
      drag.current = "none";
      if (end.kind === "leave") {
        chat.lookAway();
      } else if (end.kind === "beside") {
        show(WHOLE);
        chat.lookBeside(end.by);
      } else if (end.kind === "settle") {
        shiftY.set(withTiming(0, SETTLE));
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
    useCompetingGestures(pinch, slide),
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
      <SafeAreaView
        edges={["top", "right"]}
        style={styles.headFloat}
        pointerEvents="box-none"
      >
        <View style={styles.pictureClose}>
          <GlassButton
            testID="picture-close"
            label={words.close}
            icon="close"
            scheme={scheme}
            onPress={chat.lookAway}
            behind={behind}
          />
        </View>
      </SafeAreaView>
    </View>
  );
}
