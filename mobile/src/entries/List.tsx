import { Ionicons } from "@expo/vector-icons";
import type { ReactNode } from "react";
import { FlatList, Pressable, Text, TextInput, View } from "react-native";
import { ICON_SMALL } from "../chat/look";
import { tick } from "../feel";
import type { SiteIcon } from "../link/link";
import { EmptyCard } from "../page/Empty";
import { CHEVRON, PAGE_ICON } from "../page/look";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { entrySheets } from "./look";
import { Mark, type MarkOf } from "./Mark";

export function SearchField({
  testID,
  placeholder,
  query,
  onChange,
}: {
  readonly testID: string;
  readonly placeholder: string;
  readonly query: string;
  readonly onChange: (text: string) => void;
}) {
  const scheme = useScheme();
  const styles = entrySheets[scheme];
  const palette = palettes[scheme];
  return (
    <View style={styles.search}>
      <Ionicons name="search" size={ICON_SMALL} color={palette.muted} />
      <TextInput
        testID={testID}
        value={query}
        onChangeText={onChange}
        placeholder={placeholder}
        placeholderTextColor={palette.muted}
        returnKeyType="search"
        autoCapitalize="none"
        autoCorrect={false}
        style={styles.searchInput}
      />
      {query === "" ? null : (
        <Pressable
          testID={`${testID}-clear`}
          accessibilityRole="button"
          accessibilityLabel={words.cancel}
          onPress={() => onChange("")}
          style={styles.searchClear}
        >
          <Ionicons
            name="close-circle"
            size={ICON_SMALL}
            color={palette.muted}
          />
        </Pressable>
      )}
    </View>
  );
}

export function EntryList<T extends { readonly id: string }>({
  of,
  items,
  icons,
  away,
  noMatch,
  render,
}: {
  readonly of: "vault" | "connectors";
  readonly items: readonly T[];
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly away: boolean;
  readonly noMatch: string;
  readonly render: (item: T) => ReactNode;
}) {
  const styles = entrySheets[useScheme()];
  if (items.length === 0) {
    return (
      <EmptyCard
        testID={`${of}-no-match`}
        said={noMatch === "" ? words.nothingYet : noMatch}
      />
    );
  }
  return (
    <FlatList
      testID={`${of}-rows`}
      data={items}
      extraData={icons}
      keyExtractor={(item) => item.id}
      renderItem={({ item }) => <>{render(item)}</>}
      ItemSeparatorComponent={() => <View style={styles.seam} />}
      keyboardShouldPersistTaps="handled"
      keyboardDismissMode="on-drag"
      style={away ? styles.cardAway : styles.card}
    />
  );
}

export function EntryRow({
  testID,
  name,
  of,
  icon,
  disabled = false,
  onOpen,
  children,
}: {
  readonly testID: string;
  readonly name: string;
  readonly of: MarkOf;
  readonly icon: SiteIcon | "add" | null;
  readonly disabled?: boolean;
  readonly onOpen: () => void;
  readonly children: ReactNode;
}) {
  const scheme = useScheme();
  const styles = entrySheets[scheme];
  const palette = palettes[scheme];
  const adds = icon === "add";
  return (
    <Pressable
      testID={testID}
      accessibilityRole="button"
      accessibilityLabel={name}
      disabled={disabled}
      onPress={() => {
        tick();
        onOpen();
      }}
      style={({ pressed }) => (pressed ? styles.rowPressed : styles.row)}
    >
      {adds ? (
        <View style={styles.mark}>
          <Ionicons name="add" size={PAGE_ICON} color={palette.text} />
        </View>
      ) : (
        <Mark of={of} label={name} icon={icon} />
      )}
      <View style={styles.main}>
        <Text numberOfLines={1} style={styles.name}>
          {name}
        </Text>
        {children}
      </View>
      <Ionicons name="chevron-forward" size={CHEVRON} color={palette.muted} />
    </Pressable>
  );
}
