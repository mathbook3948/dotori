import Animated from "react-native-reanimated";
import { SvgXml } from "react-native-svg";
import { moving } from "../chat/motion";
import { icons } from "../icons.gen";
import { palettes, useScheme } from "../theme";

const SIDE = 14;

export function Spinner() {
  return (
    <Animated.View style={moving.turning}>
      <SvgXml
        xml={icons.spinner}
        width={SIDE}
        height={SIDE}
        color={palettes[useScheme()].muted}
      />
    </Animated.View>
  );
}
