import { Ionicons } from "@expo/vector-icons";
import { Text, View } from "react-native";
import type { Origin } from "../link/link";
import { palettes, type Scheme } from "../theme";
import { ICON_SMALL, type Sheet } from "./look";
import type { Head } from "./origin";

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

export function OriginHead({
  origin,
  head,
  styles,
  scheme,
}: {
  readonly origin: Origin;
  readonly head: Head;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <View testID="origin" style={styles.origin}>
      <Logo channel={origin.channel} scheme={scheme} />
      <Named
        head={head}
        alsoTo={origin.alsoTo}
        styles={styles}
        scheme={scheme}
      />
    </View>
  );
}

function Named({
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
      <Text numberOfLines={1} style={styles.originText}>
        {head.said}
      </Text>
    );
  }
  return (
    <>
      <Text style={styles.originName}>{head.name}</Text>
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
    <View testID="also-sent" style={styles.origin}>
      <Logo channel={channel} scheme={scheme} />
      <Text style={styles.originText}>{also}</Text>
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
