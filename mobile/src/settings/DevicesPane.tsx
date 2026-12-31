import { useSyncExternalStore } from "react";
import { Text, View } from "react-native";
import { useSheet } from "../chat/desk";
import { keptTogether } from "../chat/keep";
import { WideEmpty } from "../entries/WideForm";
import type { LinkedDevice, SettingsPage } from "../link/link";
import { Arrived } from "../page/Arrived";
import { FormGroup, FormNotes } from "../page/Form";
import { ADD_ICON, MARK_ICON } from "../page/formParts";
import { Icon } from "../page/Icon";
import { PaneTop } from "../page/Pane";
import { Press } from "../page/Press";
import { NamedCell, Table, TableLine, TableRow } from "../page/Table";
import { palettes, useScheme } from "../theme";
import { words } from "../words";
import { InviteCard } from "./InviteCard";
import { SettingsBody, SettingsHead, SettingsPane } from "./SettingsPane";
import { WideRow } from "./WideRow";
import { DEVICES_PART, devicesOf, sayDevices } from "./devices";
import { settings } from ".";

export function DevicesPane() {
  const shown = settings.of(DEVICES_PART);
  const page = useSyncExternalStore(shown.subscribe, shown.snapshot);
  return (
    <SettingsPane testID="setting-page" section="devices">
      <SettingsHead>
        <PaneTop title={words.partDevices} closes={false} />
      </SettingsHead>
      <SettingsBody>
        <Arrived
          value={page}
          render={(arrived, away) => <Devices page={arrived} away={away} />}
        />
      </SettingsBody>
    </SettingsPane>
  );
}

function Devices({
  page,
  away,
}: {
  readonly page: SettingsPage;
  readonly away: boolean;
}) {
  const styles = useSheet();
  const { items, invite, note } = devicesOf(page.rows);
  const here = page.rows.filter((row) => row.value.kind !== "devices");
  return (
    <>
      <FormNotes under={null} wrong={page.note} />
      <FormGroup title={words.devicesHere}>
        <View style={styles.formCard}>
          {here.map((row) => (
            <View key={row.id}>
              {row === here[0] ? null : <View style={styles.formSeam} />}
              <WideRow
                row={row}
                wrong={null}
                away={away}
                narrow={false}
                onChange={(value) => sayDevices(row.id, value)}
              />
            </View>
          ))}
        </View>
      </FormGroup>
      <View style={styles.formGroup}>
        <View style={styles.formHead}>
          <Text accessibilityRole="header" style={styles.inviteTitle}>
            {words.devicesLinked}
          </Text>
          {invite === null ? <Add away={away} /> : null}
        </View>
        {invite === null ? null : (
          <InviteCard
            invite={invite}
            note={note?.good === false ? note.text : null}
            away={away}
          />
        )}
        {invite === null && note !== null ? (
          <Text
            testID="devices-note"
            style={note.good ? styles.inviteGood : styles.inviteBad}
          >
            {keptTogether(note.text)}
          </Text>
        ) : null}
        <Linked items={items} />
      </View>
    </>
  );
}

function Add({ away }: { readonly away: boolean }) {
  const styles = useSheet();
  return (
    <Press
      testID="device-add"
      disabled={away}
      onPress={() => sayDevices("invite", "")}
      styles={styles}
      look="deskAdd"
    >
      <Icon
        name="add"
        size={ADD_ICON}
        wideSize={ADD_ICON}
        color={palettes[useScheme()].muted}
      />
      <Text style={styles.deskAddText}>{words.deviceInvite}</Text>
    </Press>
  );
}

function Linked({ items }: { readonly items: readonly LinkedDevice[] }) {
  if (items.length === 0) {
    return <WideEmpty testID="devices-none" said={words.devicesNone} />;
  }
  return (
    <Table
      columns={[
        { id: "device", name: words.deviceColumn, cell: "tableHalf" },
        { id: "state", name: words.deviceState, cell: "tableRest" },
      ]}
      ends={1}
    >
      {items.map((item) => (
        <Item key={item.id} item={item} />
      ))}
    </Table>
  );
}

function Item({ item }: { readonly item: LinkedDevice }) {
  const styles = useSheet();
  const looks = {
    linked: styles.deviceLinked,
    away: styles.tableSaidFaint,
    other_version: styles.deviceWrong,
  };
  return (
    <TableLine>
      <TableRow
        testID={`device-${item.id}`}
        removes={{
          testID: `device-remove-${item.id}`,
          label: words.deviceRemove,
          name: item.name,
          asked: "unlinkDevice",
          run: () => sayDevices("remove", item.id),
        }}
      >
        <NamedCell cell="tableHalf" name={item.name} under={item.address}>
          <View style={styles.tableMark}>
            <Icon
              name={item.browser ? "globe-outline" : "desktop-outline"}
              size={MARK_ICON}
              wideSize={MARK_ICON}
              color={palettes[useScheme()].text}
            />
          </View>
        </NamedCell>
        <View style={styles.tableRest}>
          <Text numberOfLines={1} style={looks[item.link]}>
            {item.state}
          </Text>
        </View>
      </TableRow>
    </TableLine>
  );
}
