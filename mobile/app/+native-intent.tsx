import { sampledRoute } from "../src/link";
import { opened } from "../src/pc";

export function redirectSystemPath({
  path,
  initial,
}: {
  readonly path: string;
  readonly initial: boolean;
}) {
  return initial && sampledRoute !== null ? sampledRoute : opened(path);
}
