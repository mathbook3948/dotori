import { useRouter, type Href } from "expo-router";
import { useSyncExternalStore, type ReactNode } from "react";
import { FlatList, Text, View } from "react-native";
import { tick } from "../feel";
import { glance } from "../glance";
import type { Glimpse } from "../link/link";
import { memory } from "../memory";
import { FACT, MEMORY } from "../memory/where";
import type { Glyph } from "../page/glyphs";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { ROUTINES } from "../routines/where";
import { skills } from "../skills";
import { SKILL, SKILLS } from "../skills/where";
import { palettes, size, spacing, type Scheme } from "../theme";
import { SETTINGS } from "../usage/where";
import { words } from "../words";
import { ICON_SMALL, type Sheet } from "./look";
import { keptTogether } from "./keep";

type Part = {
  readonly id: string;
  readonly icon: Glyph;
  readonly title: string;
  readonly empty: string;
  readonly to: Href;
  readonly rows: readonly Glimpse[] | undefined;
  readonly open: (id: string) => Href;
};

export function Shelf({
  styles,
  scheme,
  onLeave,
  children,
}: {
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onLeave: () => void;
  readonly children: ReactNode;
}) {
  const router = useRouter();
  const seen = useSyncExternalStore(glance.subscribe, glance.snapshot);

  function go(to: () => Href) {
    tick();
    onLeave();
    router.navigate(to());
  }

  const shelves: readonly Part[] = [
    {
      id: "routines",
      icon: "alarm-outline",
      title: words.comingRoutines,
      empty: words.noRoutines,
      to: ROUTINES,
      rows: seen?.coming,
      open: (id) => ({ pathname: ROUTINES, params: { id } }),
    },
    {
      id: "memory",
      icon: "document-text-outline",
      title: words.recentMemories,
      empty: words.noMemories,
      to: MEMORY,
      rows: seen?.learned,
      open(id) {
        memory.open(id);
        return { pathname: FACT, params: { id } };
      },
    },
    {
      id: "skills",
      icon: "book-outline",
      title: words.recentSkills,
      empty: words.noSkills,
      to: SKILLS,
      rows: seen?.changed,
      open(id) {
        skills.open(id);
        return SKILL;
      },
    },
  ];

  return (
    <>
      <View style={styles.shelfTop} />
      <FlatList
        testID="places-list"
        data={shelves}
        keyExtractor={(part) => part.id}
        style={styles.shelf}
        contentContainerStyle={styles.shelfBody}
        showsVerticalScrollIndicator={false}
        ListHeaderComponent={<>{children}</>}
        renderItem={({ item }) => (
          <ShelfPart part={item} styles={styles} scheme={scheme} onGo={go} />
        )}
      />
      <View style={styles.shelfFoot}>
        <Press
          testID="place-settings"
          onPress={() => go(() => SETTINGS)}
          styles={styles}
          look="shelfSettings"
        >
          <Icon
            name="settings-outline"
            size={ICON_SMALL}
            wideSize={size["channel-icon"]}
            color={palettes[scheme].muted}
          />
          <Text style={styles.shelfTitle}>{words.settings}</Text>
        </Press>
      </View>
    </>
  );
}

function ShelfPart({
  part,
  styles,
  scheme,
  onGo,
}: {
  readonly part: Part;
  readonly styles: Sheet;
  readonly scheme: Scheme;
  readonly onGo: (to: () => Href) => void;
}) {
  const { muted } = palettes[scheme];
  return (
    <View testID={`shelf-${part.id}`}>
      <Press
        testID={`place-${part.id}`}
        onPress={() => onGo(() => part.to)}
        styles={styles}
        look="shelfHead"
      >
        <Icon
          name={part.icon}
          size={ICON_SMALL}
          wideSize={size["channel-icon"]}
          color={muted}
        />
        <Text style={styles.shelfHeadText}>{part.title}</Text>
        <Icon
          name="chevron-forward"
          size={ICON_SMALL}
          wideSize={spacing.md}
          color={muted}
        />
      </Press>
      {part.rows?.length === 0 ? (
        <Text style={styles.shelfEmpty}>{part.empty}</Text>
      ) : null}
      <View style={styles.shelfRows}>
        {part.rows?.map((row) => (
          <Press
            key={row.id}
            testID={`glimpse-${part.id}-${row.id}`}
            onPress={() => onGo(() => part.open(row.id))}
            styles={styles}
            look="shelfRow"
          >
            <Text numberOfLines={1} style={styles.shelfTitle}>
              {keptTogether(row.title)}
            </Text>
            {row.under === null ? null : (
              <Text numberOfLines={1} style={styles.shelfUnder}>
                {row.under}
              </Text>
            )}
          </Press>
        ))}
      </View>
    </View>
  );
}
