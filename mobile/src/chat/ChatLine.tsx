import { Ionicons } from "@expo/vector-icons";
import { useRef, type ComponentRef } from "react";
import { Image, Text, View } from "react-native";
import {
  GestureDetector,
  useCompetingGestures,
  useLongPressGesture,
  usePanGesture,
} from "react-native-gesture-handler";
import Animated, {
  useAnimatedStyle,
  useSharedValue,
  withTiming,
} from "react-native-reanimated";
import type { Line, Quote, SentFile } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { lift, tick } from "../feel";
import { ICON, PULL_TO_REPLY, type Sheet } from "./look";
import { isImage, kindOf } from "../attach/names";
import { Quoted, Said } from "./Said";
import { chat } from ".";

const HOLD_MS = 320;
const SETTLE_MS = 180;
const START_PULL = 12;
const STAY_STILL = 10;

export function ChatLine({
  line,
  styles,
  scheme,
  day,
  pictures,
  onQuote,
}: {
  readonly line: Line;
  readonly pictures: ReadonlyMap<string, string>;
  readonly day: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  const bubble = useRef<ComponentRef<typeof View>>(null);
  const passed = useRef(false);
  const pull = useSharedValue(0);

  const pan = usePanGesture({
    runOnJS: true,
    activeOffsetX: [-START_PULL, START_PULL],
    failOffsetY: [-STAY_STILL, STAY_STILL],
    onUpdate(event) {
      const moved = Math.max(
        -PULL_TO_REPLY * 1.4,
        Math.min(0, event.translationX),
      );
      pull.set(moved);
      const past = moved <= -PULL_TO_REPLY;
      if (past !== passed.current) {
        passed.current = past;
        if (past) {
          tick();
        }
      }
    },
    onDeactivate() {
      if (passed.current) {
        chat.reply(line);
      }
      passed.current = false;
      pull.set(withTiming(0, { duration: SETTLE_MS }));
    },
  });

  const press = useLongPressGesture({
    runOnJS: true,
    minDuration: HOLD_MS,
    maxDistance: STAY_STILL,
    onActivate() {
      lift();
      bubble.current?.measureInWindow((x, y, width, height) => {
        chat.hold(line, { x, y, width, height });
      });
    },
  });

  const gesture = useCompetingGestures(pan, press);

  const sliding = useAnimatedStyle(() => ({
    transform: [{ translateX: pull.get() }],
  }));
  const showing = useAnimatedStyle(() => ({
    opacity: Math.min(1, -pull.get() / PULL_TO_REPLY),
  }));

  return (
    <>
      {day === null ? null : (
        <View testID="day" style={styles.day}>
          <Text style={styles.dayText}>{day}</Text>
        </View>
      )}
      <View
        testID="line"
        style={line.speaker === "owner" ? styles.ownerRow : styles.assistantRow}
      >
        <Animated.View style={[styles.replyMark, showing]}>
          <Ionicons
            name="arrow-undo-outline"
            size={ICON}
            color={palettes[scheme].muted}
          />
        </Animated.View>
        <GestureDetector gesture={gesture}>
          <Animated.View
            style={[
              line.speaker === "owner"
                ? styles.ownerSide
                : styles.assistantSide,
              sliding,
            ]}
          >
            {line.quote === null ? null : (
              <Quoted
                quote={line.quote}
                styles={styles}
                scheme={scheme}
                onQuote={onQuote}
              />
            )}
            {line.files.length === 0 ? null : (
              <View style={styles.sentFiles}>
                {line.files.map((file) => (
                  <SentChip
                    key={file.id}
                    file={file}
                    picture={pictures.get(file.name) ?? null}
                    styles={styles}
                    scheme={scheme}
                  />
                ))}
              </View>
            )}
            <View
              ref={bubble}
              style={
                line.text === ""
                  ? styles.noBubble
                  : line.speaker === "owner"
                    ? styles.ownerBubble
                    : styles.assistantBubble
              }
            >
              {line.text === "" ? null : <Said line={line} styles={styles} />}
            </View>
          </Animated.View>
        </GestureDetector>
      </View>
    </>
  );
}

function SentChip({
  file,
  picture,
  styles,
  scheme,
}: {
  readonly file: SentFile;
  readonly picture: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (picture !== null) {
    return (
      <Image
        testID="sent-picture"
        accessibilityLabel={file.name}
        source={{ uri: picture }}
        style={styles.sentPicture}
      />
    );
  }
  return (
    <View testID="sent-file" style={styles.sentFile}>
      <Ionicons
        name={isImage(file.name) ? "image-outline" : "document-outline"}
        size={ICON}
        color={palettes[scheme].muted}
      />
      <View style={styles.sentFileSaid}>
        <Text numberOfLines={1} style={styles.sentFileName}>
          {file.name}
        </Text>
        <Text style={styles.sentFileKind}>{kindOf(file.name)}</Text>
      </View>
    </View>
  );
}
