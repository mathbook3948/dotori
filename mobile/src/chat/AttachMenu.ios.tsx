import { Button, Host, Image, Menu } from "@expo/ui/swift-ui";
import { contentShape, frame, shapes } from "@expo/ui/swift-ui/modifiers";
import { palettes, type Scheme } from "../theme";
import { words } from "../words";
import type { Choices } from "./choices";
import { BUTTON, ICON, type Sheet } from "./look";

const WHOLE_BUTTON = [
  frame({ width: BUTTON, height: BUTTON }),
  contentShape(shapes.rectangle()),
];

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
    <Host style={styles.iconButton}>
      <Menu
        label={
          <Image
            systemName="plus"
            size={ICON}
            color={palettes[scheme].muted}
            modifiers={WHOLE_BUTTON}
          />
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
