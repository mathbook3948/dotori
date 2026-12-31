import { setStringAsync } from "expo-clipboard";
import { useState, type ReactNode } from "react";
import { Text, View } from "react-native";
import { done } from "../feel";
import type { Line } from "../link/link";
import { useHover } from "../page/hover";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { palettes, size, type Scheme } from "../theme";
import { words } from "../words";
import { clockName } from "./days";
import { ICON_SMALL, type Sheet } from "./look";

export function Pointed({
  line,
  label,
  styles,
  scheme,
  children,
}: {
  readonly line: Line;
  readonly label: string;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly children: ReactNode;
}) {
  const { hovered, enter, leave } = useHover();
  const owner = line.speaker === "owner";
  return (
    <View
      testID="line"
      accessible
      accessibilityLabel={label}
      style={styles.lineRow}
      onPointerEnter={enter}
      onPointerLeave={leave}
    >
      <View style={owner ? styles.ownerRow : styles.assistantRow}>
        {children}
        {hovered ? <Meta line={line} styles={styles} scheme={scheme} /> : null}
      </View>
    </View>
  );
}

function Meta({
  line,
  styles,
  scheme,
}: {
  readonly line: Line;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [copied, setCopied] = useState(false);

  function copy() {
    void setStringAsync(line.text).then(() => {
      setCopied(true);
      done();
    });
  }

  return (
    <View
      testID="line-meta"
      style={line.speaker === "owner" ? styles.lineMetaOwner : styles.lineMeta}
    >
      {line.text.trim() === "" ? null : (
        <Press
          testID="line-copy"
          label={words.copy}
          onPress={copy}
          styles={styles}
          look="lineMetaCopy"
        >
          <Icon
            name={copied ? "checkmark" : "copy-outline"}
            size={ICON_SMALL}
            wideSize={size["button-small-icon"]}
            color={palettes[scheme].muted}
          />
        </Press>
      )}
      <Text style={styles.lineMetaText}>{clockName(new Date(line.at))}</Text>
    </View>
  );
}
