import { useState } from "react";
import { Linking, Text, TextInput, View } from "react-native";
import { useSheet } from "../chat/desk";
import { ICON_SMALL } from "../chat/look";
import { Toggle } from "../chat/Toggle";
import type { SettingsRow, SettingsValue } from "../link/link";
import { CopyValue } from "../page/CopyValue";
import { FormRow } from "../page/Form";
import { boldWidth } from "../page/drawnWidth";
import { CHIP_ICON, THEME_GAP } from "../page/formParts";
import { Icon } from "../page/Icon";
import { Press } from "../page/Press";
import { Track } from "../page/Track";
import { Picker, TypedPicker } from "../picking/Picker";
import { palettes, typography, useScheme } from "../theme";
import { words } from "../words";
import { CharacterRow, Themes } from "./Choices";
import { Steps } from "./Steps";
import { fieldOf } from "./field";
import { OFF, ON } from "./store";
import { ISSUES, PROVIDER } from "./where";

type Of<Kind extends SettingsValue["kind"]> = Extract<
  SettingsValue,
  { readonly kind: Kind }
>;

type Shown = {
  readonly row: SettingsRow;
  readonly wrong: string | null;
  readonly away: boolean;
  readonly narrow: boolean;
  readonly onChange: (value: string) => void;
};

function useTyped(onChange: (value: string) => void) {
  const [typed, setTyped] = useState<string | null>(null);
  return {
    typed,
    setTyped,
    keep() {
      if (typed !== null) {
        onChange(typed);
        setTyped(null);
      }
    },
  };
}

export function WideRow(shown: Shown) {
  const { value } = shown.row;
  switch (value.kind) {
    case "text":
      return value.lines ? (
        <LinesRow shown={shown} value={value} />
      ) : (
        <FieldRow shown={shown} value={value} />
      );
    case "secret":
      return <FieldRow shown={shown} value={value} />;
    case "choice":
      return <ChoiceRow shown={shown} value={value} />;
    case "track":
      return (
        <TrackRow shown={shown} chosen={value.chosen} options={value.options} />
      );
    case "themes":
      return <ThemesRow shown={shown} value={value} />;
    case "character":
      return (
        <CharacterRow
          label={shown.row.label}
          under={shown.row.under}
          wrong={shown.wrong}
          value={value}
          disabled={shown.away}
          onChoose={shown.onChange}
        />
      );
    case "steps":
      return <Steps steps={value.steps} />;
    case "switch":
      return <SwitchRow shown={shown} on={value.on} />;
    case "copied":
      return <CopiedRow shown={shown} text={value.text} />;
    case "devices":
    case "runners":
      return null;
    default:
      return <SaidRow shown={shown} value={value} />;
  }
}

function FieldRow({
  shown,
  value,
}: {
  readonly shown: Shown;
  readonly value: Of<"text" | "secret">;
}) {
  const styles = useSheet();
  const { row, wrong, away, onChange } = shown;
  const { typed, setTyped, keep } = useTyped(onChange);
  const field = fieldOf(value);
  const blank =
    value.kind === "secret" && !value.set ? (value.blank ?? "") : field.blank;
  return (
    <FormRow
      label={row.label}
      under={row.under}
      hint={row.hint}
      wrong={wrong}
      holds="field"
    >
      <View style={styles.field}>
        <TextInput
          testID={`setting-${row.id}`}
          accessibilityLabel={row.label}
          value={typed ?? field.shown}
          onChangeText={setTyped}
          onBlur={keep}
          onSubmitEditing={keep}
          editable={!away}
          maxLength={field.longest}
          secureTextEntry={value.kind === "secret"}
          placeholder={blank}
          placeholderTextColor={palettes[useScheme()].muted}
          autoCapitalize="none"
          autoCorrect={false}
          style={styles.fieldInput}
        />
      </View>
    </FormRow>
  );
}

function LinesRow({
  shown,
  value,
}: {
  readonly shown: Shown;
  readonly value: Of<"text">;
}) {
  const styles = useSheet();
  const { row, wrong, away, onChange } = shown;
  const { typed, setTyped, keep } = useTyped(onChange);
  const text = typed ?? value.text;
  return (
    <FormRow label={row.label} under={row.under} wrong={wrong} holds="field">
      <View style={styles.fieldTall}>
        <Text aria-hidden style={styles.fieldTallGrows}>
          {`${text}\n`}
        </Text>
        <TextInput
          testID={`setting-${row.id}`}
          accessibilityLabel={row.label}
          value={text}
          onChangeText={setTyped}
          onBlur={keep}
          editable={!away}
          multiline
          maxLength={value.longest}
          placeholder={value.blank}
          placeholderTextColor={palettes[useScheme()].muted}
          style={styles.fieldTallInput}
        />
      </View>
    </FormRow>
  );
}

function ChoiceRow({
  shown,
  value,
}: {
  readonly shown: Shown;
  readonly value: Of<"choice">;
}) {
  const { row, wrong, away, narrow, onChange } = shown;
  const { typed, setTyped, keep } = useTyped(onChange);
  if (row.id === PROVIDER || row.id.endsWith(":by")) {
    return (
      <TrackRow shown={shown} chosen={value.chosen} options={value.options} />
    );
  }
  const holds = narrow ? "control" : "field";
  return (
    <FormRow label={row.label} under={row.under} wrong={wrong} holds={holds}>
      {value.longest === null ? (
        <Picker
          id={`setting-${row.id}`}
          label={row.label}
          options={value.options}
          chosen={value.chosen}
          blank={value.blank}
          narrow={narrow}
          disabled={away}
          onPick={onChange}
        />
      ) : (
        <TypedPicker
          id={`setting-${row.id}`}
          label={row.label}
          options={value.options}
          chosen={value.chosen}
          blank={value.blank}
          longest={value.longest}
          disabled={away}
          value={typed ?? value.chosen}
          onChange={setTyped}
          onLeave={keep}
          onPick={(id) => {
            setTyped(null);
            onChange(id);
          }}
        />
      )}
    </FormRow>
  );
}

function TrackRow({
  shown,
  chosen,
  options,
}: {
  readonly shown: Shown;
  readonly chosen: string;
  readonly options: Of<"track">["options"];
}) {
  const { row, wrong, away, onChange } = shown;
  return (
    <FormRow label={row.label} under={row.under} wrong={wrong} holds="track">
      <Track
        id={`setting-${row.id}`}
        chosen={chosen}
        options={options}
        disabled={away}
        onChoose={onChange}
      />
    </FormRow>
  );
}

function leastFor(themes: Of<"themes">["options"]): number {
  const widest = Math.max(
    ...themes.map((theme) =>
      boldWidth(theme.label, typography.caption.fontSize),
    ),
  );
  return widest * themes.length + THEME_GAP * (themes.length - 1);
}

function ThemesRow({
  shown,
  value,
}: {
  readonly shown: Shown;
  readonly value: Of<"themes">;
}) {
  const { row, wrong, away, onChange } = shown;
  return (
    <FormRow
      label={row.label}
      under={row.under}
      wrong={wrong}
      holds="roomy"
      least={leastFor(value.options)}
    >
      <Themes
        id={`setting-${row.id}`}
        chosen={value.chosen}
        options={value.options}
        disabled={away}
        onChoose={onChange}
      />
    </FormRow>
  );
}

function SwitchRow({
  shown,
  on,
}: {
  readonly shown: Shown;
  readonly on: boolean;
}) {
  const { row, wrong, away, onChange } = shown;
  return (
    <FormRow
      label={row.label}
      under={row.under}
      wrong={wrong}
      warns={row.status?.text}
      holds="control"
    >
      <Toggle
        id={`setting-${row.id}`}
        label={row.label}
        on={on}
        onTurn={(next) => {
          if (!away) {
            onChange(next ? ON : OFF);
          }
        }}
        styles={useSheet()}
      />
    </FormRow>
  );
}

function CopiedRow({
  shown,
  text,
}: {
  readonly shown: Shown;
  readonly text: string;
}) {
  const { row } = shown;
  return (
    <FormRow label={row.label} warns={row.status?.text} holds="field">
      <CopyValue testID={`setting-${row.id}`} text={text} shown={text} coded />
    </FormRow>
  );
}

function SaidRow({
  shown,
  value,
}: {
  readonly shown: Shown;
  readonly value: Of<"shown" | "link" | "opens">;
}) {
  const { row, wrong } = shown;
  if (value.kind === "shown" && (value.about ?? "") !== "") {
    return (
      <FormRow label={row.label} under={row.under} wrong={wrong} holds="field">
        <Built
          id={`setting-${row.id}`}
          name={value.text}
          about={value.about ?? ""}
        />
      </FormRow>
    );
  }
  return (
    <FormRow label={row.label} under={row.under} wrong={wrong} holds="control">
      <Said id={`setting-${row.id}`} value={value} />
    </FormRow>
  );
}

function Said({
  id,
  value,
}: {
  readonly id: string;
  readonly value: Of<"shown" | "link" | "opens">;
}) {
  const styles = useSheet();
  const scheme = useScheme();
  if (value.kind === "opens") {
    return null;
  }
  if (value.kind === "shown") {
    return (
      <Text testID={id} selectable style={styles.formShown}>
        {value.text}
      </Text>
    );
  }
  if (id === `setting-${ISSUES}`) {
    return (
      <Press
        testID={id}
        label={words.openIt}
        onPress={() => {
          void Linking.openURL(value.url);
        }}
        styles={styles}
        look="tableButton"
      >
        <Icon
          name="open-outline"
          size={ICON_SMALL}
          color={palettes[scheme].muted}
        />
      </Press>
    );
  }
  return (
    <Text
      testID={id}
      accessibilityRole="link"
      onPress={() => {
        void Linking.openURL(value.url);
      }}
      style={styles.formLink}
    >
      {value.text}
    </Text>
  );
}

function Built({
  id,
  name,
  about,
}: {
  readonly id: string;
  readonly name: string;
  readonly about: string;
}) {
  const styles = useSheet();
  return (
    <View testID={id} style={styles.formChip}>
      <Icon
        name="hardware-chip-outline"
        size={CHIP_ICON}
        wideSize={CHIP_ICON}
        color={palettes[useScheme()].muted}
      />
      <View style={styles.formChipSaid}>
        <Text style={styles.formChipName}>{name}</Text>
        <Text style={styles.formNote}>{about}</Text>
      </View>
    </View>
  );
}
