import { Ionicons } from "@expo/vector-icons";
import { useRouter } from "expo-router";
import { useSyncExternalStore } from "react";
import { FlatList, Image, Pressable, Text, View } from "react-native";
import Animated from "react-native-reanimated";
import { keptTogether } from "../chat/keep";
import { ICON_SMALL, sheets, type Sheet } from "../chat/look";
import { moving } from "../chat/motion";
import { iconOf, initialOf } from "../entries/filter";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import { Page } from "../page/Page";
import { Failed, WrongFoot } from "../page/Wrong";
import { tick } from "../feel";
import type { SiteIcon, SkillList, SkillRow } from "../link/link";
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
    <Page testID="skills" title={words.skills} aboveEdge>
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
    </Page>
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
        <Failed testID="skills-failed" failed={list.failed} />
      </EmptyPart>
    );
  }
  return (
    <View style={styles.listPage}>
      <FlatList
        data={list.skills}
        extraData={icons}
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
      <WrongFoot
        broken={list.broken}
        brokenID="skill-broken"
        failed={list.failed}
        failedID="skills-failed"
      />
    </View>
  );
}

function filesSaid(count: number): string {
  return count === 1
    ? words.skillFile
    : filled(words.skillFiles, { count: String(count) });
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
