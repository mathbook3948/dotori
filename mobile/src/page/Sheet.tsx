import type { ReactNode } from "react";
import { Modal, View, useWindowDimensions } from "react-native";
import {
  GestureDetector,
  GestureHandlerRootView,
} from "react-native-gesture-handler";
import { KeyboardAvoidingView } from "react-native-keyboard-controller";
import Animated, {
  Easing,
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { usePanGesture } from "../fingers";
import { STAY_STILL } from "../chat/pull";
import { START_SLIDE, landsOpen, slidTo } from "../chat/slide";
import { tick } from "../feel";
import { useWide } from "../room";
import { motion, spacing, useScheme } from "../theme";
import { words } from "../words";
import { pageSheets } from "./look";
import { sheet } from "./store";
import { VeilBy } from "./Veil";

const SLIDE = {
  duration: Number.parseInt(motion.sheet.duration, 10),
  easing: Easing.bezier(0.32, 0.72, 0, 1),
};

const FADE = {
  duration: Number.parseInt(motion["message-enter"].duration, 10),
  easing: Easing.out(Easing.cubic),
};

export function Sheet({
  id,
  testID,
  holds = false,
  roomy = false,
  onClose,
  children,
}: {
  readonly id: string;
  readonly testID: string;
  readonly holds?: boolean;
  readonly roomy?: boolean;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  const wide = useWide();
  const takes = wide ? FADE : SLIDE;
  const screen = useWindowDimensions();
  const shown = useSharedValue(0);
  const tall = useSharedValue(screen.height);

  function raise() {
    shown.set(withTiming(1, takes));
  }

  function lower() {
    shown.set(withTiming(0, takes));
  }

  function leave() {
    sheet.leave(id, onClose);
  }

  const how = {
    lasts: takes.duration,
    lower,
    dragged(moved: number) {
      shown.set(slidTo(true, -moved, tall.get()));
    },
    dropped(moved: number, velocity: number, canceled: boolean) {
      if (holds || canceled || landsOpen(true, -moved, -velocity, tall.get())) {
        raise();
      } else {
        tick();
        leave();
      }
    },
  };

  const slid = useAnimatedStyle(() => ({
    opacity: wide ? shown.get() : 1,
    transform: [
      { translateY: (1 - shown.get()) * (wide ? spacing.rise : tall.get()) },
    ],
  }));

  return (
    <Modal
      transparent
      animationType="none"
      statusBarTranslucent
      navigationBarTranslucent
      onRequestClose={leave}
    >
      <GestureHandlerRootView style={styles.sheetRoot}>
        <VeilBy
          testID="sheet-away"
          label={words.jobClose}
          shown={shown}
          onPress={holds ? raise : leave}
        />
        <Animated.View
          style={[styles.sheetSpot, slid]}
          pointerEvents="box-none"
        >
          <KeyboardAvoidingView
            behavior="padding"
            style={wide ? styles.sheetRoomWide : styles.sheetRoom}
            pointerEvents="box-none"
          >
            <SafeAreaView
              testID={testID}
              edges={["bottom"]}
              style={
                wide
                  ? roomy
                    ? styles.sheetRoomy
                    : styles.sheetWide
                  : styles.sheet
              }
              onLayout={(event) => {
                tall.set(event.nativeEvent.layout.height);
                sheet.raised(id, how);
                if (!sheet.leaving(id)) {
                  raise();
                }
              }}
            >
              {children}
            </SafeAreaView>
          </KeyboardAvoidingView>
        </Animated.View>
      </GestureHandlerRootView>
    </Modal>
  );
}

export function SheetHead({
  id,
  children,
}: {
  readonly id: string;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  const wide = useWide();
  const pan = usePanGesture({
    runOnJS: true,
    touchAction: "none",
    enabled: !wide,
    activeOffsetY: START_SLIDE,
    failOffsetY: -START_SLIDE,
    failOffsetX: [-STAY_STILL, STAY_STILL],
    onUpdate(event) {
      sheet.dragged(id, event.translationY);
    },
    onDeactivate(event) {
      sheet.dropped(id, event.translationY, event.velocityY, event.canceled);
    },
  });
  return (
    <GestureDetector gesture={pan}>
      <View testID="sheet-head">
        <View style={wide ? styles.sheetGripWide : styles.sheetGrip} />
        {children}
      </View>
    </GestureDetector>
  );
}
