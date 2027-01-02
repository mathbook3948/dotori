import { useIsFocused, useRouter } from "expo-router";
import type { ReactNode } from "react";
import { Text, TextInput, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL } from "../chat/look";
import { SIDES } from "../room";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import type { Glyph } from "./glyphs";
import { Icon } from "./Icon";
import { Press } from "./Press";
import { Away } from "./Veil";

const SEARCH_ICON = 15;

export function useToChat(): () => void {
  const router = useRouter();
  return () => router.dismissTo("/");
}

export function Pane({
  testID,
  onClose = null,
  children,
}: {
  readonly testID: string;
  readonly onClose?: (() => void) | null;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  const front = useIsFocused();
  const toChat = useToChat();
  return (
    <SafeAreaView
      edges={SIDES}
      style={front ? styles.paneRoom : styles.paneUnder}
    >
      <Away
        testID="page-outside"
        label={words.close}
        onPress={onClose ?? toChat}
      />
      <View testID={testID} style={styles.pane}>
        {children}
      </View>
    </SafeAreaView>
  );
}

export function PaneButton({
  testID,
  label,
  icon,
  onPress,
}: {
  readonly testID: string;
  readonly label: string;
  readonly icon: Glyph;
  readonly onPress: () => void;
}) {
  return (
    <Press
      testID={testID}
      label={label}
      onPress={onPress}
      styles={useSheet()}
      look="stripButton"
    >
      <Icon name={icon} size={ICON_SMALL} color={palettes[useScheme()].muted} />
    </Press>
  );
}

export function PaneMain({ children }: { readonly children: ReactNode }) {
  const styles = useSheet();
  return <View style={styles.paneMain}>{children}</View>;
}

export function PaneHead({ children }: { readonly children: ReactNode }) {
  const styles = useSheet();
  return <View style={styles.paneHead}>{children}</View>;
}

export function PaneTop({
  title,
  onBack = null,
  closes = true,
  children,
}: {
  readonly title: string;
  readonly onBack?: (() => void) | null;
  readonly closes?: boolean;
  readonly children?: ReactNode;
}) {
  const styles = useSheet();
  const toChat = useToChat();
  return (
    <View style={styles.paneTop}>
      {onBack === null ? null : (
        <View style={styles.paneBack}>
          <PaneButton
            testID="back"
            label={words.back}
            icon="chevron-back"
            onPress={onBack}
          />
        </View>
      )}
      <Text
        testID="page-title"
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.paneTitle}
      >
        {title}
      </Text>
      <View style={closes ? styles.paneClose : styles.paneEnd}>
        {children}
        {closes ? (
          <PaneButton
            testID="close"
            label={words.close}
            icon="close"
            onPress={toChat}
          />
        ) : null}
      </View>
    </View>
  );
}

export function PaneAbout({
  said,
  children,
}: {
  readonly said: string;
  readonly children?: ReactNode;
}) {
  const styles = useSheet();
  return said === "" ? null : (
    <View style={styles.paneHeadUnder}>
      <Text testID="page-about" style={styles.paneAbout}>
        {keptTogether(said)}
      </Text>
      {children}
    </View>
  );
}

const searchPlaces = {
  title: "paneSearchTitle",
  under: "paneSearchUnder",
  beside: "paneSearchBeside",
} as const;

export function PaneSearch({
  testID,
  value,
  placeholder,
  place = "under",
  onChange,
}: {
  readonly testID: string;
  readonly value: string;
  readonly placeholder: string;
  readonly place?: keyof typeof searchPlaces;
  readonly onChange: (value: string) => void;
}) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  return (
    <View style={styles[searchPlaces[place]]}>
      <View style={styles.paneSearch}>
        <Icon
          name="search"
          size={ICON_SMALL}
          wideSize={SEARCH_ICON}
          color={muted}
        />
        <TextInput
          testID={testID}
          value={value}
          onChangeText={onChange}
          placeholder={placeholder}
          placeholderTextColor={muted}
          returnKeyType="search"
          autoCorrect={false}
          style={styles.paneSearchInput}
        />
      </View>
    </View>
  );
}
