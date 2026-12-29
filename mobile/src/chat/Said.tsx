import { keptTogether } from "./keep";
import { Ionicons } from "@expo/vector-icons";
import { useSyncExternalStore } from "react";
import { Pressable, Text, View } from "react-native";
import type { Line, Quote } from "../link/link";
import { persona } from "../persona";
import { palettes, type Scheme } from "../theme";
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
  styles,
  scheme,
  onQuote,
}: {
  readonly quote: Quote;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onQuote: (quote: Quote) => void;
}) {
  return (
    <Pressable
      testID="quote"
      accessibilityRole="button"
      accessibilityLabel={words.toQuoted}
      onPress={() => onQuote(quote)}
      style={styles.quoted}
    >
      <QuoteText quote={quote} styles={styles} scheme={scheme} />
    </Pressable>
  );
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
  const by = quote.by === "owner" ? words.me : look.name;
  return (
    <>
      <Ionicons
        name="arrow-undo-outline"
        size={ICON}
        color={palettes[scheme].muted}
      />
      <View style={styles.quoteSaid}>
        <Text style={styles.quoteBy} numberOfLines={1}>
          {by}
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
