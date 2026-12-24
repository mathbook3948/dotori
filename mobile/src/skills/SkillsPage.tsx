import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Image, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { SafeAreaView } from "react-native-safe-area-context";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL, moving, sheets, type Sheet } from "../chat/look";
import { PageHead } from "../chat/PageHead";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { tick } from "../feel";
import type { Hinted, SiteIcon, SkillList, SkillRow } from "../link/link";
import { palettes, useScheme, type Scheme } from "../theme";
import { filled, words } from "../words";
import { SKILL } from "./where";
import { skills } from ".";

export function SkillsPage() {
  const scheme = useScheme();
  const styles = sheets[scheme];
  const { list, icons } = useSyncExternalStore(
    skills.subscribe,
    skills.snapshot,
  );
  return (
    <SafeAreaView
      testID="skills"
      edges={["top", "bottom"]}
      style={styles.screen}
    >
      <PageHead title={words.skills} />
      <Arrived
        value={list}
        render={(arrived) => (
          <Listed
            list={arrived}
            icons={icons}
            styles={styles}
            scheme={scheme}
          />
        )}
      />
    </SafeAreaView>
  );
}

function Listed({
  list,
  icons,
  styles,
  scheme,
}: {
  readonly list: SkillList;
  readonly icons: ReadonlyMap<string, SiteIcon>;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (list.skills.length === 0 && list.broken.length === 0) {
    return (
      <EmptyPart
        testID="skills-empty"
        icon="book-outline"
        title={list.empty.title}
        hint={list.empty.hint}
      >
        <Failed failed={list.failed} styles={styles} />
      </EmptyPart>
    );
  }
  return (
    <View style={styles.listPage}>
      <FlatList
        data={list.skills}
        keyExtractor={(row) => row.id}
        renderItem={({ item }) => (
          <Skill
            row={item}
            icon={iconOf(icons, item.site)}
            styles={styles}
            scheme={scheme}
          />
        )}
        ItemSeparatorComponent={() => <View style={styles.pageSeam} />}
        style={styles.pageCard}
      />
      <View style={styles.pageFoot}>
        {list.broken.map((broken) => (
          <Broken key={broken.id} broken={broken} styles={styles} />
        ))}
        <Failed failed={list.failed} styles={styles} />
      </View>
    </View>
  );
}

function Broken({
  broken,
  styles,
}: {
  readonly broken: Hinted;
  readonly styles: Sheet;
}) {
  return (
    <View testID="skill-broken" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{broken.title}</Text>
      <Text style={styles.pageWrongHint}>{keptTogether(broken.hint)}</Text>
    </View>
  );
}

function Failed({
  failed,
  styles,
}: {
  readonly failed: string | null;
  readonly styles: Sheet;
}) {
  return failed === null ? null : (
    <View testID="skills-failed" style={styles.pageWrong}>
      <Text style={styles.pageWrongTitle}>{keptTogether(failed)}</Text>
    </View>
  );
}

export function filesSaid(count: number): string {
  return count === 1
    ? words.skillFile
    : filled(words.skillFiles, { count: String(count) });
}

export function iconOf(
  icons: ReadonlyMap<string, SiteIcon>,
  site: string | null,
): SiteIcon | null {
  return site === null ? null : (icons.get(site) ?? null);
}

function Skill({
  row,
  icon,
  styles,
  scheme,
}: {
  readonly row: SkillRow;
  readonly icon: SiteIcon | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  const router = useRouter();
  const palette = palettes[scheme];

  function opened() {
    tick();
    skills.open(row.name);
    router.navigate(SKILL);
  }

  return (
    <Pressable
      testID={`skill-${row.id}`}
      accessibilityRole="button"
      accessibilityLabel={row.name}
      onPress={opened}
      style={styles.routineRow}
    >
      <SiteMark site={row.site} icon={icon} styles={styles} scheme={scheme} />
      <View style={styles.routineMain}>
        <Text style={styles.routineName}>{keptTogether(row.name)}</Text>
        <Text numberOfLines={2} style={styles.routineUnder}>
          {keptTogether(row.summary)}
        </Text>
        <Text style={styles.routineUnder}>{filesSaid(row.files)}</Text>
      </View>
      <Ionicons
        name="chevron-forward"
        size={ICON_SMALL}
        color={palette.muted}
      />
    </Pressable>
  );
}

export function SiteMark({
  site,
  icon,
  styles,
  scheme,
}: {
  readonly site: string | null;
  readonly icon: SiteIcon | null;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  if (site === null) {
    return (
      <View style={styles.routineMark}>
        <Ionicons
          name="book-outline"
          size={ICON_SMALL + 2}
          color={palettes[scheme].text}
        />
      </View>
    );
  }
  if (icon?.reading === true) {
    return (
      <Animated.View
        testID="site-mark-reading"
        style={[styles.routineMark, moving.breathing]}
      />
    );
  }
  const picture = icon?.picture ?? null;
  return (
    <View style={styles.routineMark}>
      {picture === null ? (
        <Text style={styles.markLetter}>{initialOf(site)}</Text>
      ) : (
        <Image
          testID="site-mark-picture"
          source={{ uri: `data:image/png;base64,${picture}` }}
          style={styles.markPicture}
        />
      )}
    </View>
  );
}

function initialOf(site: string): string {
  const [first] = Array.from(site);
  return (first ?? "?").toUpperCase();
}
