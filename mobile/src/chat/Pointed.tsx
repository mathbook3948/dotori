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
        {hovered ? (
          <Meta
            text={line.text}
            at={line.at}
            owner={owner}
            styles={styles}
            scheme={scheme}
          />
        ) : null}
      </View>
    </View>
  );
}

export function PointedCard({
  text,
  at,
  styles,
  scheme,
  children,
}: {
  readonly text: string;
  readonly at: number;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly children: ReactNode;
}) {
  const { hovered, enter, leave } = useHover();
  return (
    <View onPointerEnter={enter} onPointerLeave={leave}>
      {children}
      {hovered && at > 0 ? (
        <Meta
          text={text}
          at={at}
          owner={false}
          styles={styles}
          scheme={scheme}
        />
      ) : null}
    </View>
  );
}

function Meta({
  text,
  at,
  owner,
  styles,
  scheme,
}: {
  readonly text: string;
  readonly at: number;
  readonly owner: boolean;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const [copied, setCopied] = useState(false);

  function copy() {
    void setStringAsync(text).then(() => {
      setCopied(true);
      done();
    });
  }

  return (
    <View
      testID="line-meta"
      style={owner ? styles.lineMetaOwner : styles.lineMeta}
    >
      {text.trim() === "" ? null : (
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
      <Text style={styles.lineMetaText}>{clockName(new Date(at))}</Text>
    </View>
  );
}
