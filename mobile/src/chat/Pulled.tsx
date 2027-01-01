import { useRef, useState, type ReactNode } from "react";
import { View } from "react-native";
import { GestureDetector } from "react-native-gesture-handler";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { useLongPressGesture, usePanGesture } from "../fingers";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { tick } from "../feel";
import { motion } from "../theme";
import { ICON, type Sheet } from "./look";
import {
  STAY_STILL,
  START_PULL,
  isPast,
  pulledTo,
  REPLY_REACH,
  reachOf,
  type Pulling,
} from "./pull";

const SETTLE = {
  duration: Number.parseInt(motion.follow.duration, 10),
  easing: Easing.out(Easing.cubic),
};
const POP = {
  duration: Number.parseInt(motion.hover.duration, 10),
  easing: Easing.out(Easing.cubic),
};
const SMALLEST = 0.6;
const POPPED = 0.15;

export type PullAction = { readonly name: string; readonly label: string };

export function Pulled({
  testID,
  shape,
  styles,
  icon,
  color,
  said,
  onPulled,
  heldBy,
  children,
}: {
  readonly testID: string;
  readonly shape: Pulling;
  readonly styles: Sheet;
  readonly icon: Glyph;
  readonly color: string;
  readonly said?: {
    readonly label: string;
    readonly actions: readonly PullAction[];
    readonly onAction: (name: string) => void;
  };
  readonly onPulled: (() => void) | null;
  readonly heldBy?: ReturnType<typeof useLongPressGesture>;
  readonly children: ReactNode;
}) {
  const [width, setWidth] = useState(0);
  const reach = reachOf(shape, width);
  const passed = useRef(false);
  const pull = useSharedValue(0);
  const ready = useSharedValue(0);

  const pan = usePanGesture({
    runOnJS: true,
    touchAction: "pan-y",
    enabled: onPulled !== null,
    activeOffsetX: -START_PULL,
    failOffsetX: START_PULL,
    failOffsetY: [-STAY_STILL, STAY_STILL],
    requireToFail: heldBy,
    onUpdate(event) {
      const moved = pulledTo(event.translationX, reach);
      pull.set(moved);
      const past = isPast(moved, reach);
      if (past !== passed.current) {
        passed.current = past;
        ready.set(withTiming(past ? 1 : 0, POP));
        if (past) {
          tick();
        }
      }
    },
    onDeactivate(event) {
      if (passed.current && !event.canceled) {
        onPulled?.();
      }
      passed.current = false;
      pull.set(withTiming(0, SETTLE));
      ready.set(withTiming(0, SETTLE));
    },
  });

  const moving = useAnimatedStyle(() => ({
    transform: [{ translateX: pull.get() }],
  }));
  const showing = useAnimatedStyle(() => {
    const shown = Math.min(1, Math.max(0, -pull.get() / REPLY_REACH));
    return {
      opacity: shown,
      transform: [
        {
          scale:
            (SMALLEST + (1 - SMALLEST) * shown) * (1 + POPPED * ready.get()),
        },
      ],
    };
  });

  return (
    <GestureDetector gesture={pan}>
      <View
        testID={testID}
        style={shape === "routine" ? styles.routineSlot : styles.lineRow}
        onLayout={(event) => setWidth(event.nativeEvent.layout.width)}
        accessible={said !== undefined}
        accessibilityLabel={said?.label}
        accessibilityActions={said?.actions}
        onAccessibilityAction={(event) =>
          said?.onAction(event.nativeEvent.actionName)
        }
      >
        <Animated.View
          pointerEvents="none"
          style={[
            shape === "routine" ? styles.routineGone : styles.replyMark,
            showing,
          ]}
        >
          <Icon name={icon} size={ICON} color={color} />
        </Animated.View>
        <Animated.View
          style={[
            shape === "routine"
              ? styles.routineRow
              : shape === "owner"
                ? styles.ownerRow
                : styles.assistantRow,
            moving,
          ]}
        >
          {children}
        </Animated.View>
      </View>
    </GestureDetector>
  );
}
