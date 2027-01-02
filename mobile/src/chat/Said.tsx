import { Icon } from "../page/Icon";
import { keptTogether } from "./keep";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import type { Line, Quote } from "../link/link";
import { persona } from "../persona";
import { palettes, size, type Scheme } from "../theme";
import { words } from "../words";
import { ICON, type Sheet } from "./look";
import { typedOf } from "./drawn";
import { Pieces } from "./Pieces";
import { openingOf } from "./quote";
import { Rich } from "./Rich";
import { Snug } from "./Snug";

export function Said({
  line,
  alone,
  styles,
}: {
  readonly line: Line;
  readonly alone: boolean;
  readonly styles: Sheet;
}) {
  if (line.speaker === "owner") {
    return <Words line={line} styles={styles} />;
  }
  return <Rich blocks={line.blocks} alone={alone} styles={styles} />;
}

function Words({
  line,
  styles,
}: {
  readonly line: Line;
  readonly styles: Sheet;
}) {
  return (
    <Snug said={line.text} styles={styles} testID="said">
      <Text>
        <Pieces
          pieces={typedOf(line.text, line.blocks)}
          owner
          styles={styles}
        />
      </Text>
    </Snug>
  );
}

export function Quoted({
  quote,
  laps,
  styles,
  scheme,
  onQuote,
}: {
  readonly quote: Quote;
  readonly laps: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  return (
    <Pressable
      testID="quote"
      accessibilityRole="button"
      accessibilityLabel={words.toQuoted}
      onPress={() => onQuote(quote)}
      style={[styles.quoted, laps ? styles.quotedLapped : null]}
    >
      <Icon
        name="arrow-undo-outline"
        size={size["button-small-icon"]}
        color={palettes[scheme].muted}
      />
      <View style={styles.quotedSaid}>
        <Text style={styles.quoteBy} numberOfLines={1}>
          {speakerOf(quote, look.name)}
        </Text>
        <Text style={styles.quoteText} numberOfLines={1}>
          {openingOf(quote).replace(/\s+/g, " ")}
        </Text>
      </View>
    </Pressable>
  );
}

function speakerOf(quote: Quote, assistant: string) {
  return quote.by === "owner" ? words.me : assistant;
}

export function QuoteText({
  quote,
  styles,
  scheme,
}: {
  readonly quote: Quote;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const look = useSyncExternalStore(persona.subscribe, persona.snapshot);
  return (
    <>
      <Icon
        name="arrow-undo-outline"
        size={ICON}
        color={palettes[scheme].muted}
      />
      <View style={styles.quoteSaid}>
        <Text style={styles.quoteBy} numberOfLines={1}>
          {speakerOf(quote, look.name)}
        </Text>
        <Text
          style={styles.quoteText}
          numberOfLines={2}
          lineBreakStrategyIOS="hangul-word"
        >
          {keptTogether(openingOf(quote))}
        </Text>
      </View>
    </>
  );
}
