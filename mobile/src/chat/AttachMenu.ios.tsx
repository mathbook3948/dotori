import { Button, Host, Image, Menu } from "@expo/ui/swift-ui";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import type { Choices } from "./AttachMenu";
import { ICON, type Sheet } from "./look";

export function AttachMenu({
  choices,
  styles,
  scheme,
}: {
  readonly choices: Choices;
  readonly styles: Sheet;
  readonly scheme: Scheme;
}) {
  return (
    <Host matchContents style={styles.iconButton}>
      <Menu
        label={
          <Image systemName="plus" size={ICON} color={palettes[scheme].muted} />
        }
      >
        <Button
          label={words.photoLibrary}
          systemImage="photo.on.rectangle"
          onPress={choices.photos}
        />
        <Button
          label={words.takePhoto}
          systemImage="camera"
          onPress={choices.camera}
        />
        <Button
          label={words.files}
          systemImage="folder"
          onPress={choices.files}
        />
      </Menu>
    </Host>
  );
}
