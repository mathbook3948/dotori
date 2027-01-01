import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import { Figure } from "../character/Character";
import { still } from "../character/look";
import { useSheet } from "../chat/desk";
import type {
  Dress,
  DressRow,
  SettingsValue,
  ThemeOption,
  ThemeSide,
} from "../link/link";
import { BADGE_ICON } from "../page/formParts";
import { FormRow } from "../page/Form";
import { Icon } from "../page/Icon";
import { wornOf } from "../persona/store";
import { paints, palettes, placed, size, useScheme } from "../theme";
import { words } from "../words";

type Chooses = {
  readonly id: string;
  readonly chosen: string;
  readonly disabled: boolean;
  readonly onChoose: (id: string) => void;
};

export function Themes({
  id,
  chosen,
  disabled,
  onChoose,
  options,
}: Chooses & { readonly options: readonly ThemeOption[] }) {
  const styles = useSheet();
  return (
    <View role="radiogroup" style={styles.themes}>
      {options.map((option) => (
        <Pressable
          key={option.id}
          testID={`${id}-${option.id}`}
          role="radio"
          aria-checked={option.id === chosen}
          accessibilityLabel={option.label}
          disabled={disabled}
          onPress={() => onChoose(option.id)}
          style={styles.themeTile}
        >
          <View
            style={
              option.id === chosen ? styles.themePictureOn : styles.themePicture
            }
          >
            <Half side={option.light} look="themeLight" />
            <Half side={option.dark} look="themeDark" />
          </View>
          <Text
            numberOfLines={1}
            style={option.id === chosen ? styles.themeNameOn : styles.themeName}
          >
            {option.label}
          </Text>
        </Pressable>
      ))}
    </View>
  );
}

function Half({
  side,
  look,
}: {
  readonly side: ThemeSide;
  readonly look: "themeLight" | "themeDark";
}) {
  const styles = useSheet();
  return (
    <View style={[styles[look], placed({ backgroundColor: side.canvas })]}>
      <View
        style={[styles.themeLine, placed({ backgroundColor: side.line })]}
      />
      <View
        style={[styles.themePrimary, placed({ backgroundColor: side.primary })]}
      />
    </View>
  );
}

export function CharacterRow({
  label,
  under,
  wrong,
  value,
  disabled,
  onChoose,
}: {
  readonly label: string;
  readonly under: string | null;
  readonly wrong: string | null;
  readonly value: Extract<SettingsValue, { readonly kind: "character" }>;
  readonly disabled: boolean;
  readonly onChoose: (id: string) => void;
}) {
  const styles = useSheet();
  const scheme = useScheme();
  const palette = palettes[scheme];
  const [open, setOpen] = useState(false);
  return (
    <View>
      <FormRow label={label} under={under} wrong={wrong} holds="control">
        <Pressable
          testID="setting-character"
          accessibilityRole="button"
          accessibilityLabel={words.dress}
          aria-expanded={open}
          onPress={() => setOpen(!open)}
          style={styles.dressNow}
        >
          <Figure
            look={wornOf(value.worn)}
            side={size.avatar}
            ground={palette.raised}
            scheme={scheme}
            moving={still}
          />
          <View style={styles.dressBadge}>
            <Icon
              name="pencil-outline"
              size={BADGE_ICON}
              wideSize={BADGE_ICON}
              color={palette.canvas}
            />
          </View>
        </Pressable>
      </FormRow>
      {open ? (
        <View testID="wardrobe">
          <View style={styles.formSeam} />
          <View style={styles.dressRows}>
            {value.rows.map((row) => (
              <Dresses
                key={row.id}
                row={row}
                first={row === value.rows[0]}
                worn={value.worn}
                disabled={disabled}
                onChoose={onChoose}
              />
            ))}
          </View>
        </View>
      ) : null}
    </View>
  );
}

function Dresses({
  row,
  first,
  worn,
  disabled,
  onChoose,
}: {
  readonly row: DressRow;
  readonly first: boolean;
  readonly worn: Dress;
  readonly disabled: boolean;
  readonly onChoose: (id: string) => void;
}) {
  const styles = useSheet();
  return (
    <FormRow label={row.name} holds="tiles">
      <View
        role="radiogroup"
        style={[styles.dressChoices, first ? styles.dressPresets : null]}
      >
        {row.choices.map((dress) => (
          <Choice
            key={dress.id}
            dress={dress}
            paints={row.paints}
            on={dress.id === worn.id}
            disabled={disabled}
            onChoose={onChoose}
          />
        ))}
      </View>
    </FormRow>
  );
}

function choiceLook(part: DressRow["paints"], on: boolean) {
  if (part === "") {
    return on ? "dressChoiceOn" : "dressChoice";
  }
  return on ? "dressDotOn" : "dressDot";
}

function Choice({
  dress,
  paints: part,
  on,
  disabled,
  onChoose,
}: {
  readonly dress: Dress;
  readonly paints: DressRow["paints"];
  readonly on: boolean;
  readonly disabled: boolean;
  readonly onChoose: (id: string) => void;
}) {
  const styles = useSheet();
  const scheme = useScheme();
  const look = wornOf(dress);
  return (
    <Pressable
      testID={`dress-${dress.id}`}
      role="radio"
      aria-checked={on}
      disabled={disabled}
      onPress={() => onChoose(dress.id)}
      style={styles[choiceLook(part, on)]}
    >
      {part === "" ? (
        <Figure
          look={look}
          side={size.swatch}
          ground={palettes[scheme].surface}
          scheme={scheme}
          moving={still}
        />
      ) : (
        <View
          style={[
            styles.dressPaint,
            placed({ backgroundColor: paints[scheme][look[part]] }),
          ]}
        />
      )}
    </Pressable>
  );
}
