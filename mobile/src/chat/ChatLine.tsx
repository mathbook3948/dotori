import { Ionicons } from "@expo/vector-icons";
import { useRef, useSyncExternalStore, type ComponentRef } from "react";
import { Image, Text, View } from "react-native";
import {
  GestureDetector,
  useLongPressGesture,
} from "react-native-gesture-handler";
import type { Line, Quote, SentFile } from "../link/link";
import type { Sought } from "./store";
import { palettes, type Scheme } from "../theme";
import { lift } from "../feel";
import { persona } from "../persona";
import { words } from "../words";
import Animated from "react-native-reanimated";
import { ICON, moving, type Sheet } from "./look";
import { Pulled } from "./Pulled";
import { STAY_STILL } from "./pull";
import { isImage, kindOf } from "../attach/names";
import { Quoted, Said } from "./Said";
import { chat } from ".";

const HOLD_MS = 320;
const REPLYING = [{ name: "reply", label: words.reply }];
const REPLYING_OR_QUOTED = [
  ...REPLYING,
  { name: "quoted", label: words.toQuoted },
];

export function ChatLine({
  line,
  styles,
  scheme,
  day,
  pictures,
  flash,
  onQuote,
}: {
  readonly line: Line;
  readonly flash: Sought | null;
  readonly pictures: ReadonlyMap<string, string>;
  readonly day: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  const bubble = useRef<ComponentRef<typeof View>>(null);
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  const by = line.speaker === "owner" ? words.me : look.name;
  const what =
    line.text === ""
      ? line.files.map((file) => file.name).join(", ")
      : line.text;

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

  return (
    <>
      {day === null ? null : (
        <View testID="day" style={styles.day}>
          <Text style={styles.dayText}>{day}</Text>
        </View>
      )}
      <Pulled
        testID="line"
        shape={line.speaker === "owner" ? "owner" : "assistant"}
        styles={styles}
        icon="arrow-undo-outline"
        color={palettes[scheme].muted}
        heldBy={press}
        onPulled={() => chat.reply(line)}
        said={{
          label: `${by}, ${what}`,
          actions: line.quote === null ? REPLYING : REPLYING_OR_QUOTED,
          onAction: (name) => {
            if (name === "reply") {
              chat.reply(line);
            } else if (name === "quoted" && line.quote !== null) {
              onQuote(line.quote);
            }
          },
        }}
      >
        {flash === null ? null : (
          <Animated.View
            key={flash.id}
            testID="sought"
            pointerEvents="none"
            style={[styles.soughtBand, moving.sought]}
          />
        )}
        <GestureDetector gesture={press}>
          <View
            style={
              line.speaker === "owner" ? styles.ownerSide : styles.assistantSide
            }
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
          </View>
        </GestureDetector>
      </Pulled>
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
