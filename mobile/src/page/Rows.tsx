import { Ionicons } from "@expo/vector-icons";
import { openURL } from "expo-linking";
import type { ReactNode } from "react";
import { Pressable, Text, View } from "react-native";
import { keptTogether } from "../chat/keep";
import { tick } from "../feel";
import { palettes, useScheme } from "../theme";
import { CHEVRON, PAGE_ICON, pageSheets } from "./look";

export type Icon = keyof typeof Ionicons.glyphMap;

export function Group({
  testID,
  away = false,
  children,
}: {
  readonly testID?: string;
  readonly away?: boolean;
  readonly children: ReactNode;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <View testID={testID} style={away ? styles.groupAway : styles.group}>
      {children}
    </View>
  );
}

export function Named({
  label,
  under,
  wide = false,
}: {
  readonly label: string;
  readonly under: string | null;
  readonly wide?: boolean;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <View style={wide ? styles.namedWide : styles.named}>
      <Text numberOfLines={2} style={styles.label}>
        {label}
      </Text>
      {under === null ? null : (
        <Text style={styles.under}>{keptTogether(under)}</Text>
      )}
    </View>
  );
}

export function OpensRow({
  testID,
  icon,
  label,
  onOpen,
}: {
  readonly testID: string;
  readonly icon: Icon;
  readonly label: string;
  readonly onOpen: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];

  function opened() {
    tick();
    onOpen();
  }

  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      onPress={opened}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <Ionicons name={icon} size={PAGE_ICON} color={palette.text} />
      <Named label={label} under={null} wide />
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}

export function ShownRow({
  testID,
  label,
  under,
  value,
}: {
  readonly testID?: string;
  readonly label: string;
  readonly under: string | null;
  readonly value: string;
}) {
  const styles = pageSheets[useScheme()];
  return (
    <View testID={testID} style={styles.row}>
      <Named label={label} under={under} />
      <Text
        selectable
        numberOfLines={1}
        ellipsizeMode="middle"
        style={styles.value}
      >
        {value}
      </Text>
    </View>
  );
}

export function LinkRow({
  testID,
  label,
  under,
  value,
  url,
}: {
  readonly testID: string;
  readonly label: string;
  readonly under: string | null;
  readonly value: string;
  readonly url: string;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];

  function opened() {
    tick();
    void openURL(url);
  }

  return (
    <Pressable
      testID={testID}
      accessibilityRole="link"
      accessibilityLabel={label}
      onPress={opened}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <Named label={label} under={under} />
      <Text numberOfLines={1} ellipsizeMode="middle" style={styles.value}>
        {value}
      </Text>
      <Ionicons
        name="open-outline"
        size={CHEVRON}
        color={palettes[scheme].muted}
      />
    </Pressable>
  );
}

export function PreviewRow({
  testID,
  label,
  under,
  value,
  onOpen,
}: {
  readonly testID: string;
  readonly label: string;
  readonly under: string | null;
  readonly value: string;
  readonly onOpen: () => void;
}) {
  const scheme = useScheme();
  const styles = pageSheets[scheme];
  const palette = palettes[scheme];

  function opened() {
    tick();
    onOpen();
  }

  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityValue={{ text: value }}
      onPress={opened}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <Named label={label} under={under} />
      <Text numberOfLines={1} style={styles.value}>
        {value}
      </Text>
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}

export function ActionRow({
  testID,
  label,
  removes,
  onAct,
}: {
  readonly testID: string;
  readonly label: string;
  readonly removes: boolean;
  readonly onAct: () => void;
}) {
  const styles = pageSheets[useScheme()];

  function acted() {
    tick();
    onAct();
  }

  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      onPress={acted}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      <Text style={removes ? styles.removes : styles.acts}>{label}</Text>
    </Pressable>
  );
}
