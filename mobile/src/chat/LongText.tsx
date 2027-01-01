import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { Icon } from "../page/Icon";
import { useWide } from "../room";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import { Fold } from "./Fold";
import { ICON_SMALL, type Sheet as Look } from "./look";
import { partsOf } from "./long";
import { chat } from ".";

export type LongLook = "askCode" | "askValue" | "outputText";

export function LongText({
  title,
  text,
  shown,
  look,
  styles,
  scheme,
}: {
  readonly title: string;
  readonly text: string;
  readonly shown: string;
  readonly look: LongLook;
  readonly styles: Look;
  readonly scheme: Scheme;
}) {
  const wide = useWide();
  const [open, setOpen] = useState(false);
  if (wide) {
    return (
      <View style={styles.long}>
        {open ? (
          <WholeText text={text} look={look} styles={styles} />
        ) : (
          <Text testID="long-shown" selectable style={styles[look]}>
            {shown}
          </Text>
        )}
        <Fold
          testID="long-open"
          label={open ? words.showLess : words.showWhole}
          open={open}
          styles={styles}
          scheme={scheme}
          onPress={() => setOpen(!open)}
        />
      </View>
    );
  }
  return (
    <View style={styles.long}>
      <Text testID="long-shown" selectable style={styles[look]}>
        {shown}
      </Text>
      <Pressable
        testID="long-open"
        accessibilityRole="button"
        onPress={() => chat.unfold({ title, text, code: look !== "askValue" })}
        style={styles.longOpen}
      >
        <Text style={styles.askNote}>{words.showWhole}</Text>
        <Icon
          name="chevron-forward"
          size={ICON_SMALL}
          wideSize={ICON_SMALL}
          color={palettes[scheme].muted}
        />
      </Pressable>
    </View>
  );
}

export function WholeText({
  text,
  look,
  styles,
}: {
  readonly text: string;
  readonly look: LongLook;
  readonly styles: Look;
}) {
  return (
    <View>
      {partsOf(text).map((part) => (
        <Text key={part.id} selectable style={styles[look]}>
          {part.text}
        </Text>
      ))}
    </View>
  );
}
