import { MaterialCommunityIcons } from "@expo/vector-icons";
import { useRef, useState } from "react";
import { Image, Text, View, type LayoutChangeEvent } from "react-native";
import {
  GestureDetector,
  useCompetingGestures,
  useSimultaneousGestures,
} from "react-native-gesture-handler";
import Animated, {
  useAnimatedStyle,
  useSharedValue,
} from "react-native-reanimated";
import { usePanGesture, usePinchGesture, useTapGesture } from "../fingers";
import { POINTER, type Sheet } from "../chat/look";
import { tick } from "../feel";
import { palettes, placed } from "../theme";
import { words } from "../words";
import {
  clickLines,
  holdLines,
  letGoLine,
  moveLine,
  wheelLine,
  type OnPage,
  type Picture,
} from "./screen";
import {
  WHOLE,
  kept,
  nudged,
  onPage,
  pageMoved,
  panned,
  pointed,
  shownIn,
  unzoomed,
  zoomed,
  type Area,
  type View as Shown,
} from "./touch";
import { browser } from ".";

const LOOK = "dark";
const HOLD_TO_DRAG_MS = 400;

type StageTrack = {
  view: Shown;
  held: OnPage | null;
  dragged: OnPage | null;
};

type StageContext = {
  readonly track: StageTrack;
  readonly area: Area | null;
  readonly picture: Picture | null;
  readonly trackpad: boolean;
  readonly readPointer: () => OnPage | null;
  readonly onPoint: (at: OnPage) => void;
  readonly show: (next: Shown) => void;
};

function under(context: StageContext, x: number, y: number): OnPage | null {
  if (context.area === null || context.picture === null) {
    return null;
  }
  return onPage(
    unzoomed({ x, y }, context.track.view),
    context.area,
    context.picture,
  );
}

function aimed(context: StageContext, x: number, y: number): OnPage | null {
  return context.trackpad ? context.readPointer() : under(context, x, y);
}

function byPage(context: StageContext, x: number, y: number): OnPage | null {
  if (context.area === null || context.picture === null) {
    return null;
  }
  return pageMoved(
    { x: x / context.track.view.zoom, y: y / context.track.view.zoom },
    context.area,
    context.picture,
  );
}

function nudge(context: StageContext, x: number, y: number): OnPage | null {
  const from = context.readPointer();
  const by = byPage(context, x, y);
  if (from === null || context.picture === null || by === null) {
    return null;
  }
  return nudged(from, by, context.picture);
}

function scroll(context: StageContext, x: number, y: number, moved: OnPage) {
  const at = under(context, x, y);
  const by = byPage(context, moved.x, moved.y);
  if (at !== null && by !== null) {
    browser.input([wheelLine(at, -by.x, -by.y)]);
  }
}

function click(context: StageContext, x: number, y: number) {
  const at = aimed(context, x, y);
  if (at !== null) {
    context.onPoint(at);
    browser.input(clickLines(at, "left"));
  }
}

function startDrag(context: StageContext, x: number, y: number) {
  const at = aimed(context, x, y);
  context.track.dragged = null;
  if (at !== null) {
    tick();
    context.onPoint(at);
    context.track.held = at;
  }
}

function updateDrag(
  context: StageContext,
  x: number,
  y: number,
  changeX: number,
  changeY: number,
) {
  const from = context.track.held;
  if (from === null) {
    return;
  }
  if (context.track.dragged === null) {
    context.track.dragged = from;
    browser.input(holdLines(from));
  }
  const at = context.trackpad
    ? nudge(context, changeX, changeY)
    : under(context, x, y);
  if (at !== null) {
    context.track.dragged = at;
    context.onPoint(at);
    browser.input([moveLine(at)]);
  }
}

function endDrag(track: StageTrack, canceled: boolean) {
  const from = track.held;
  const to = track.dragged;
  track.held = null;
  track.dragged = null;
  if (to !== null) {
    browser.input([letGoLine(to)]);
  } else if (from !== null && !canceled) {
    browser.input(clickLines(from, "right"));
  }
}

function updateSlide(
  context: StageContext,
  x: number,
  y: number,
  changeX: number,
  changeY: number,
) {
  if (context.trackpad) {
    const at = nudge(context, changeX, changeY);
    if (at !== null) {
      context.onPoint(at);
      browser.input([moveLine(at)]);
    }
    return;
  }
  if (context.track.view.zoom > 1 && context.area !== null) {
    context.show(
      panned(context.track.view, { x: changeX, y: changeY }, context.area),
    );
    return;
  }
  scroll(context, x, y, { x: changeX, y: changeY });
}

export function BrowserStage({
  picture,
  waiting,
  trackpad,
  pointer,
  readPointer,
  onPoint,
  styles,
}: {
  readonly picture: Picture | null;
  readonly waiting: boolean;
  readonly trackpad: boolean;
  readonly pointer: OnPage | null;
  readonly readPointer: () => OnPage | null;
  readonly onPoint: (at: OnPage) => void;
  readonly styles: Sheet;
}) {
  const palette = palettes[LOOK];
  const track = useRef<StageTrack>({ view: WHOLE, held: null, dragged: null });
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

  function context(): StageContext {
    return {
      track: track.current,
      area,
      picture,
      trackpad,
      readPointer,
      onPoint,
      show,
    };
  }

  function laid(event: LayoutChangeEvent) {
    const { width, height } = event.nativeEvent.layout;
    setArea({ width, height });
    show(kept(track.current.view, { width, height }));
  }

  const tap = useTapGesture({
    runOnJS: true,
    touchAction: "none",
    onActivate(event) {
      click(context(), event.x, event.y);
    },
  });

  const drag = usePanGesture({
    runOnJS: true,
    touchAction: "none",
    maxPointers: 1,
    activateAfterLongPress: HOLD_TO_DRAG_MS,
    onActivate(event) {
      startDrag(context(), event.x, event.y);
    },
    onUpdate(event) {
      updateDrag(context(), event.x, event.y, event.changeX, event.changeY);
    },
    onDeactivate(event) {
      endDrag(track.current, event.canceled);
    },
  });

  const slide = usePanGesture({
    runOnJS: true,
    touchAction: "none",
    maxPointers: 1,
    onUpdate(event) {
      updateSlide(context(), event.x, event.y, event.changeX, event.changeY);
    },
  });

  const twoSlide = usePanGesture({
    runOnJS: true,
    touchAction: "none",
    minPointers: 2,
    onUpdate(event) {
      scroll(context(), event.x, event.y, {
        x: event.changeX,
        y: event.changeY,
      });
    },
  });

  const pinch = usePinchGesture({
    runOnJS: true,
    touchAction: "none",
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
  });

  const touch = useCompetingGestures(
    tap,
    useSimultaneousGestures(pinch, twoSlide),
    drag,
    slide,
  );

  const image =
    area === null || picture === null ? null : shownIn(area, picture);
  const marked =
    !trackpad || pointer === null || area === null || picture === null
      ? null
      : pointed(pointer, area, picture);

  return (
    <GestureDetector gesture={touch}>
      <View testID="browser-page" onLayout={laid} style={styles.browserArea}>
        <Animated.View style={[styles.browserStage, staged]}>
          {image === null || picture === null ? null : (
            <Image
              testID="browser-shot"
              source={{ uri: picture.uri }}
              style={[styles.browserShot, placed(image)]}
            />
          )}
          {marked === null ? null : (
            <View
              testID="browser-pointer"
              pointerEvents="none"
              style={[
                styles.browserPointer,
                placed({ left: marked.x, top: marked.y }),
              ]}
            >
              <MaterialCommunityIcons
                name="cursor-default"
                size={POINTER}
                color={palette.text}
              />
            </View>
          )}
        </Animated.View>
        {waiting ? (
          <View style={styles.browserWaiting}>
            <Text style={styles.browserWaitingText}>{words.taking}</Text>
          </View>
        ) : null}
      </View>
    </GestureDetector>
  );
}
