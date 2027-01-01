import {
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentRef,
  type RefObject,
} from "react";
import { Image, View, type LayoutChangeEvent } from "react-native";
import {
  GestureDetector,
  useCompetingGestures,
  useExclusiveGestures,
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
import { usePanGesture, usePinchGesture, useTapGesture } from "../fingers";
import { Veil } from "../page/Veil";
import { sent } from "../sent";
import { SAVES, save, share } from "../sent/hand";
import { motion, type Scheme } from "../theme";
import { words } from "../words";
import { SHARE_ICON } from "./acts";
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

type PictureTrack = {
  view: Shown;
  pinching: boolean;
  drag: Drag;
};

function updateSlide(
  track: PictureTrack,
  area: Area | null,
  changeX: number,
  changeY: number,
  translationY: number,
  show: (next: Shown) => void,
  pullDown: (y: number) => void,
) {
  if (area === null || track.pinching) {
    return;
  }
  if (track.drag === "closer") {
    show(panned(track.view, { x: changeX, y: changeY }, area));
  } else if (track.drag === "rest") {
    pullDown(Math.max(0, translationY));
  }
}

function endSlide(
  track: PictureTrack,
  translationX: number,
  translationY: number,
  canceled: boolean,
  reset: () => void,
  settle: () => void,
) {
  const end = dragEnd(
    track.drag,
    track.view.zoom,
    { x: translationX, y: translationY },
    canceled || track.pinching,
  );
  track.drag = "none";
  if (end.kind === "leave") {
    chat.lookAway();
  } else if (end.kind === "beside") {
    reset();
    chat.lookBeside(end.by);
  } else if (end.kind === "settle") {
    settle();
  }
}

function toggleZoom(current: Shown, x: number, y: number, area: Area): Shown {
  return current.zoom > 1 ? WHOLE : zoomed(WHOLE, { x, y }, CLOSER, area);
}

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
  const { uris } = useSyncExternalStore(sent.subscribe, sent.snapshot);
  const track = useRef<PictureTrack>({
    view: WHOLE,
    pinching: false,
    drag: "none",
  });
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
    track.current.view = next;
    zoom.set(next.zoom);
    shiftX.set(next.x);
    shiftY.set(next.y);
  }

  function laid(event: LayoutChangeEvent) {
    const { width, height } = event.nativeEvent.layout;
    setArea({ width, height });
    show(kept(track.current.view, { width, height }));
  }

  const pinch = usePinchGesture({
    runOnJS: true,
    touchAction: "none",
    onActivate() {
      track.current.pinching = true;
      track.current.drag = "none";
    },
    onUpdate(event) {
      if (area !== null) {
        show(
          zoomed(
            track.current.view,
            { x: event.focalX, y: event.focalY },
            event.scaleChange,
            area,
          ),
        );
      }
    },
    onDeactivate() {
      track.current.pinching = false;
    },
  });

  const slide = usePanGesture({
    runOnJS: true,
    touchAction: "none",
    maxPointers: 1,
    onActivate() {
      track.current.drag = dragStart(
        track.current.view.zoom,
        track.current.pinching,
      );
    },
    onUpdate(event) {
      updateSlide(
        track.current,
        area,
        event.changeX,
        event.changeY,
        event.translationY,
        show,
        (y) => shiftY.set(y),
      );
    },
    onDeactivate(event) {
      endSlide(
        track.current,
        event.translationX,
        event.translationY,
        event.canceled,
        () => show(WHOLE),
        () => shiftY.set(withTiming(0, SETTLE)),
      );
    },
  });

  const twice = useTapGesture({
    runOnJS: true,
    touchAction: "none",
    numberOfTaps: 2,
    onActivate(event) {
      if (area !== null) {
        show(toggleZoom(track.current.view, event.x, event.y, area));
      }
    },
  });

  const once = useTapGesture({
    runOnJS: true,
    touchAction: "none",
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
          {uris.has(picture.id) ? (
            <>
              {SAVES ? (
                <GlassButton
                  testID="picture-save"
                  label={words.saveFile}
                  icon="download-outline"
                  scheme={scheme}
                  onPress={() => void save(picture.uri)}
                  behind={behind}
                />
              ) : null}
              <GlassButton
                testID="picture-share"
                label={words.share}
                icon={SHARE_ICON}
                scheme={scheme}
                onPress={() => void share(picture.uri)}
                behind={behind}
              />
            </>
          ) : null}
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
