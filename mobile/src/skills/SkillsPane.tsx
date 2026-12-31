import { useRouter } from "expo-router";
import { useState, useSyncExternalStore } from "react";
import { ScrollView, Text } from "react-native";
import { useSheet } from "../chat/desk";
import { finds, iconOf } from "../entries/filter";
import type { SiteIcon, SkillList, SkillRow } from "../link/link";
import { Arrived } from "../page/Arrived";
import { EmptyPart } from "../page/Empty";
import {
  Pane,
  PaneAbout,
  PaneHead,
  PaneMain,
  PaneSearch,
  PaneTop,
} from "../page/Pane";
import {
  NamedCell,
  Table,
  TableLine,
  TableRow,
  type Column,
} from "../page/Table";
import { Failed, WrongFoot } from "../page/Wrong";
import { useScheme } from "../theme";
import { filled, words } from "../words";
import { SiteMark } from "./SiteMark";
import { SKILL } from "./where";
import { skills } from ".";

export function SkillsPane() {
  const styles = useSheet();
  const { list, icons } = useSyncExternalStore(
    skills.subscribe,
    skills.snapshot,
  );
  const [query, setQuery] = useState("");

  return (
    <Pane testID="skills">
      <PaneMain>
        <PaneHead>
          <PaneTop title={words.skills} />
          <PaneAbout said={list?.about ?? ""} />
          {list === null || holdsNothing(list) ? null : (
            <PaneSearch
              testID="skills-search"
              value={query}
              placeholder={words.searchSkills}
              onChange={setQuery}
            />
          )}
        </PaneHead>
        <ScrollView
          style={styles.paneBody}
          contentContainerStyle={styles.paneInside}
        >
          <Arrived
            value={list}
            render={(arrived) => (
              <Listed list={arrived} query={query} icons={icons} />
            )}
          />
        </ScrollView>
      </PaneMain>
    </Pane>
  );
}

function holdsNothing(list: SkillList): boolean {
  return list.skills.length === 0 && list.broken.length === 0;
}

function Listed({
  list,
  query,
  icons,
}: {
  readonly list: SkillList;
  readonly query: string;
  readonly icons: ReadonlyMap<string, SiteIcon>;
}) {
  const styles = useSheet();
  if (holdsNothing(list)) {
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
  const found = list.skills.filter((row) =>
    finds(query, [row.name, row.summary, row.site ?? ""]),
  );
  const broken = list.broken.filter((row) => finds(query, [row.title]));
  const columns: readonly Column[] = [
    { id: "skill", name: words.skillColumn, cell: "tableNamedWide" },
    { id: "files", name: words.filesColumn, cell: "tableFiles" },
  ];
  return (
    <>
      {found.length === 0 && broken.length === 0 ? (
        <Text testID="skills-missed" style={styles.paneSaid}>
          {words.noSkillFound}
        </Text>
      ) : null}
      {found.length === 0 ? null : (
        <Table columns={columns} ends={2}>
          {found.map((row) => (
            <Skill key={row.id} row={row} icon={iconOf(icons, row.site)} />
          ))}
        </Table>
      )}
      <WrongFoot
        broken={broken}
        brokenID="skill-broken"
        failed={list.failed}
        failedID="skills-failed"
      />
    </>
  );
}

function Skill({
  row,
  icon,
}: {
  readonly row: SkillRow;
  readonly icon: SiteIcon | null;
}) {
  const styles = useSheet();
  const scheme = useScheme();
  const router = useRouter();
  const { opened } = useSyncExternalStore(skills.subscribe, skills.snapshot);
  const page = opened?.name === row.name ? opened.page : null;

  function open() {
    skills.open(row.name);
    router.navigate(SKILL);
  }

  return (
    <TableLine>
      <TableRow
        testID={`skill-${row.id}`}
        removes={{
          testID: `skill-remove-${row.id}`,
          label: words.removeSkill,
          name: row.name,
          asked: "removeSkill",
          ready: page !== null,
          onAsk: () => skills.open(row.name),
          run() {
            if (page !== null) {
              skills.remove(page);
            }
          },
        }}
        opens={{ label: row.name, mark: "chevron-forward", run: open }}
      >
        <NamedCell cell="tableNamedWide" name={row.name} under={row.summary}>
          <SiteMark
            site={row.site}
            icon={icon}
            styles={styles}
            scheme={scheme}
          />
        </NamedCell>
        <Text
          numberOfLines={1}
          style={[styles.tableFiles, styles.tableSaidFaint]}
        >
          {row.files === 1
            ? words.oneFile
            : filled(words.fileCount, { count: String(row.files) })}
        </Text>
      </TableRow>
    </TableLine>
  );
}
