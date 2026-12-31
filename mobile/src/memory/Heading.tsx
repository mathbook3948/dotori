import { useState, type ReactNode } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import type { HeadingName, MemorySection } from "../link/link";
import { GROUP } from "../link/remembered";
import { Icon } from "../page/Icon";
import { PaneButton } from "../page/Pane";
import { Press } from "../page/Press";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { headingIcon } from "./icons";
import { memory } from ".";

const DAY = "day";

export function Heading({
  section,
  first,
}: {
  readonly section: MemorySection;
  readonly first: boolean;
}) {
  const styles = useSheet();
  return (
    <View testID={`memory-section-${section.id}`}>
      {first ? null : <View style={styles.factPart} />}
      {section.name === "" ? null : holdsMore(section) ? (
        <Opening section={section} />
      ) : (
        <Named section={section} />
      )}
    </View>
  );
}

function holdsMore({ names, groups, members }: MemorySection): boolean {
  return names.length + groups.length + members.length > 0;
}

function Opening({ section }: { readonly section: MemorySection }) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const [open, setOpen] = useState(false);
  return (
    <View>
      <Press
        testID={`memory-heading-${section.id}`}
        label={section.name}
        state={{ expanded: open }}
        styles={styles}
        look="factHeadingOpens"
        onPress={() => setOpen(!open)}
      >
        <Naming section={section} />
        <Icon
          name={open ? "chevron-up" : "chevron-down"}
          size={ICON_SMALL}
          color={muted}
        />
      </Press>
      {open ? <Joined section={section} /> : null}
    </View>
  );
}

function Joined({ section }: { readonly section: MemorySection }) {
  const styles = useSheet();
  const { id, kind, name, names, groups, members } = section;
  return (
    <View testID="memory-joined" style={styles.factJoined}>
      {names.length === 0 ? null : (
        <Column title={words.otherNames}>
          {names.map((other) => (
            <JoinedName
              key={other.id}
              name={other}
              onUndo={
                kind === GROUP ? memory.splitGroupName : memory.splitAlias
              }
            />
          ))}
        </Column>
      )}
      {groups.length === 0 ? null : (
        <Column title={words.inGroups}>
          {groups.map((group) => (
            <View key={group.id}>
              <JoinedName
                name={group}
                undo={words.leaveGroup}
                onUndo={(from) => memory.leaveGroup(id, from)}
              />
              {group.names.map((other) => (
                <JoinedName
                  key={other.id}
                  name={other}
                  under
                  onUndo={memory.splitGroupName}
                />
              ))}
            </View>
          ))}
        </Column>
      )}
      {members.length === 0 ? null : (
        <Column title={words.groupMembers}>
          {members.map((member) => (
            <JoinedName
              key={member.id}
              name={member}
              undo={words.leaveGroup}
              onUndo={(from) => memory.leaveGroup(from, name)}
            />
          ))}
        </Column>
      )}
    </View>
  );
}

function Column({
  title,
  children,
}: {
  readonly title: string;
  readonly children: ReactNode;
}) {
  const styles = useSheet();
  return (
    <View>
      <Text style={styles.factJoinedTitle}>{title}</Text>
      {children}
    </View>
  );
}

function JoinedName({
  name,
  under = false,
  undo = words.splitName,
  onUndo,
}: {
  readonly name: HeadingName;
  readonly under?: boolean;
  readonly undo?: string;
  readonly onUndo: (id: string) => void;
}) {
  const styles = useSheet();
  return (
    <View style={under ? styles.factJoinedUnder : styles.factJoinedRow}>
      <Text numberOfLines={1} style={styles.factJoinedName}>
        {name.name}
      </Text>
      <PaneButton
        testID={`memory-undo-${name.id}`}
        label={undo}
        icon="arrow-undo"
        onPress={() => onUndo(name.id)}
      />
    </View>
  );
}

function Named({ section }: { readonly section: MemorySection }) {
  const styles = useSheet();
  const icon = headingIcon(section.kind);
  if (icon === null) {
    return (
      <Text
        accessibilityRole="header"
        style={section.kind === DAY ? styles.factDay : styles.factRest}
      >
        {section.name}
      </Text>
    );
  }
  return (
    <View style={styles.factHeading}>
      <Naming section={section} />
    </View>
  );
}

function Naming({ section }: { readonly section: MemorySection }) {
  const styles = useSheet();
  const { muted } = palettes[useScheme()];
  const icon = headingIcon(section.kind);
  return (
    <>
      {icon === null ? null : (
        <Icon name={icon} size={ICON_SMALL} color={muted} />
      )}
      <Text
        accessibilityRole="header"
        numberOfLines={1}
        style={styles.factHeadingName}
      >
        {section.name}
      </Text>
      {section.caption === "" ? null : (
        <Text numberOfLines={1} style={styles.factHeadingUnder}>
          {section.caption}
        </Text>
      )}
    </>
  );
}
