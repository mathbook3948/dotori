import { Pressable, Text, View } from "react-native";
import type { Line, Quote, Speaker } from "../link/link";
import { words } from "../words";
import type { Sheet } from "./look";

const SPEAKERS: Readonly<Record<Speaker, string>> = {
  owner: words.me,
  assistant: words.assistant,
};

export function Said({
  line,
  styles,
  onQuote,
}: {
  readonly line: Line;
  readonly styles: Sheet;
  readonly onQuote: (quote: Quote) => void;
}) {
  const quote = line.quote;
  return (
    <View>
      {quote === null ? null : (
        <Pressable
          testID="quote"
          accessibilityRole="button"
          accessibilityLabel={words.toQuoted}
          onPress={() => onQuote(quote)}
        >
          <QuoteText quote={quote} styles={styles} />
        </Pressable>
      )}
      <Text testID="said" style={styles.lineText}>
        {line.text}
      </Text>
    </View>
  );
}

export function QuoteText({
  quote,
  styles,
}: {
  readonly quote: Quote;
  readonly styles: Sheet;
}) {
  return (
    <View style={styles.quote}>
      <Text style={styles.quoteBy} numberOfLines={1}>
        {SPEAKERS[quote.by]}
      </Text>
      <Text style={styles.quoteText} numberOfLines={2}>
        {quote.text}
      </Text>
    </View>
  );
}
