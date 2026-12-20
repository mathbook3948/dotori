import { Ionicons } from "@expo/vector-icons";
import { Text, View } from "react-native";
import Animated from "react-native-reanimated";
import type { Room, Traffic } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { ICON_SMALL, moving, type Sheet } from "./look";
import { Rich } from "./Rich";
import { headOf, type Head } from "./traffic";

type Glyph = keyof typeof Ionicons.glyphMap;

const LOGOS: ReadonlyMap<string, Glyph> = new Map<string, Glyph>([
  ["slack", "logo-slack"],
  ["discord", "logo-discord"],
  ["telegram", "paper-plane-outline"],
  ["routine", "alarm-outline"],
]);

export function logoOf(channel: string): Glyph | null {
  return LOGOS.get(channel) ?? null;
}

export function TrafficLine({
  traffic,
  room,
  styles,
  scheme,
}: {
  readonly traffic: Traffic;
  readonly room: Room | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const head = headOf(traffic, room);
  const said = traffic.text.trim() !== "";
  return (
    <Animated.View
      testID="traffic"
      style={[
        traffic.mine ? styles.trafficMine : styles.traffic,
        moving.entering,
      ]}
    >
      <View style={styles.trafficHead}>
        <Logo channel={traffic.channel} scheme={scheme} />
        <Said
          head={head}
          alsoTo={traffic.alsoTo}
          styles={styles}
          scheme={scheme}
        />
      </View>
      {said ? <Bubble traffic={traffic} styles={styles} /> : null}
    </Animated.View>
  );
}

function Said({
  head,
  alsoTo,
  styles,
  scheme,
}: {
  readonly head: Head;
  readonly alsoTo: string | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (head.kind === "room") {
    return (
      <Text numberOfLines={1} style={styles.trafficText}>
        {head.said}
      </Text>
    );
  }
  return (
    <>
      <Text style={styles.trafficName}>{head.name}</Text>
      {head.also !== null && alsoTo !== null ? (
        <Also
          channel={alsoTo}
          also={head.also}
          styles={styles}
          scheme={scheme}
        />
      ) : null}
    </>
  );
}

function Also({
  channel,
  also,
  styles,
  scheme,
}: {
  readonly channel: string;
  readonly also: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View testID="also-sent" style={styles.trafficHead}>
      <Logo channel={channel} scheme={scheme} />
      <Text style={styles.trafficText}>{also}</Text>
    </View>
  );
}

function Bubble({
  traffic,
  styles,
}: {
  readonly traffic: Traffic;
  readonly styles: Sheet;
}) {
  if (traffic.mine) {
    return (
      <View style={styles.ownerBubble}>
        <Text selectable style={styles.ownerText}>
          {traffic.text}
        </Text>
      </View>
    );
  }
  return (
    <View style={styles.assistantBubble}>
      <Rich blocks={traffic.blocks} styles={styles} />
    </View>
  );
}

function Logo({
  channel,
  scheme,
}: {
  readonly channel: string;
  readonly scheme: Scheme;
}) {
  const glyph = LOGOS.get(channel);
  return glyph === undefined ? null : (
    <Ionicons name={glyph} size={ICON_SMALL} color={palettes[scheme].muted} />
  );
}
