import { useSyncExternalStore } from "react";
import {
  Modal,
  ScrollView,
  Text,
  TextInput,
  View,
  useWindowDimensions,
} from "react-native";
import { useSheet } from "../chat/desk";
import type { SettingsOption } from "../link/link";
import {
  CHECK_ICON,
  FIELD_ICON,
  MENU_EDGE,
  MENU_ROW,
  MENU_ROWS,
  MENU_TOLD,
  MENU_WIDE,
} from "../page/formParts";
import { Icon } from "../page/Icon";
import { MarkTile } from "../page/MarkTile";
import { Press } from "../page/Press";
import { Away } from "../page/Veil";
import { palettes, placed, spacing, useScheme, type Place } from "../theme";
import { words } from "../words";
import { matching } from "./filter";
import { optionId, type Field, type Picking } from "./store";
import { picking } from ".";

export function PickMenu() {
  const now = useSyncExternalStore(picking.subscribe, picking.snapshot);
  return now === null ? null : (
    <Modal
      transparent
      animationType="none"
      onRequestClose={picking.close}
      onShow={picking.shown}
    >
      <Away
        testID="pick-away"
        label={words.closeMenu}
        onPress={picking.close}
      />
      <Menu now={now} />
    </Modal>
  );
}

function placeOf(
  field: Field,
  wide: number,
  tall: number,
  screen: number,
): Place {
  const under = field.y + field.height + spacing.xs;
  const fits = under + tall <= screen - spacing.sm;
  const over = Math.max(spacing.sm, field.y - spacing.xs - tall);
  return { left: field.x, width: wide, top: fits ? under : over };
}

function Menu({ now }: { readonly now: Picking }) {
  const styles = useSheet();
  const { height } = useWindowDimensions();
  const seeks = now.options.length > MENU_ROWS;
  const options = matching(now.options, now.query);
  const rows = Math.min(MENU_ROWS, Math.max(1, options.length));
  const told = now.options.some(({ about }) => about !== undefined);
  const list = rows * (told ? MENU_TOLD : MENU_ROW) + 2 * MENU_EDGE;
  const wide = told ? Math.max(now.field.width, MENU_WIDE) : now.field.width;
  const tall = seeks ? list + MENU_ROW + 1 : list;
  return (
    <View
      testID={`${now.id}-menu`}
      style={[styles.pickMenu, placed(placeOf(now.field, wide, tall, height))]}
    >
      {seeks ? <Seek id={now.id} query={now.query} /> : null}
      <ScrollView style={placed({ height: list })}>
        <Options now={now} options={options} />
      </ScrollView>
    </View>
  );
}

function Seek({ id, query }: { readonly id: string; readonly query: string }) {
  const styles = useSheet();
  return (
    <View style={styles.pickSearch}>
      <Icon
        name="search"
        size={FIELD_ICON}
        wideSize={FIELD_ICON}
        color={palettes[useScheme()].muted}
      />
      <TextInput
        testID={`${id}-search`}
        accessibilityLabel={words.findPick}
        placeholder={words.findPick}
        placeholderTextColor={palettes[useScheme()].muted}
        autoFocus
        autoCorrect={false}
        value={query}
        onChangeText={picking.seek}
        style={styles.fieldInput}
      />
    </View>
  );
}

function Options({
  now,
  options,
}: {
  readonly now: Picking;
  readonly options: readonly SettingsOption[];
}) {
  const styles = useSheet();
  const lit = options[now.at];
  if (options.length === 0) {
    return (
      <View style={styles.pickList}>
        <View style={styles.pickRow}>
          <Text testID={`${now.id}-nothing`} style={styles.fieldTextBlank}>
            {words.noMatch}
          </Text>
        </View>
      </View>
    );
  }
  return (
    <View role="menu" style={styles.pickList}>
      {options.map((option) => (
        <Option
          key={option.id}
          option={option}
          named={optionId(now.id, options.indexOf(option))}
          chosen={option.id === now.chosen}
          lit={option === lit}
          mark={now.marks?.[option.id]}
        />
      ))}
    </View>
  );
}

function Option({
  option,
  named,
  chosen,
  lit,
  mark,
}: {
  readonly option: SettingsOption;
  readonly named: string;
  readonly chosen: boolean;
  readonly lit: boolean;
  readonly mark: string | undefined;
}) {
  const styles = useSheet();
  const { text } = palettes[useScheme()];
  if (option.about !== undefined) {
    return (
      <View nativeID={named}>
        <Press
          testID={`pick-${option.id}`}
          role="menuitem"
          onPress={() => picking.pick(option.id)}
          styles={styles}
          look={lit ? "pickToldOn" : "pickTold"}
        >
          <MarkTile xml={mark} />
          <View style={styles.tableLines}>
            <Text numberOfLines={1} style={styles.tableName}>
              {option.label}
            </Text>
            <Text numberOfLines={1} style={styles.tableUnder}>
              {option.about}
            </Text>
          </View>
        </Press>
      </View>
    );
  }
  return (
    <View nativeID={named}>
      <Press
        testID={`pick-${option.id}`}
        role="menuitem"
        state={{ selected: chosen }}
        onPress={() => picking.pick(option.id)}
        styles={styles}
        look={lit ? "pickRowOn" : "pickRow"}
      >
        <Text
          numberOfLines={1}
          style={chosen ? styles.pickLabelOn : styles.pickLabel}
        >
          {option.label}
        </Text>
        {option.usual === true ? (
          <Text style={styles.formNote}>{words.defaultPick}</Text>
        ) : null}
        <View style={styles.pickMark}>
          {chosen ? (
            <Icon
              name="checkmark"
              size={CHECK_ICON}
              wideSize={CHECK_ICON}
              color={text}
            />
          ) : null}
        </View>
      </Press>
    </View>
  );
}
