import { draft, joined, welcoming } from ".";
import { invitedByLink } from "./code";

declare const location: { readonly href: string; readonly pathname: string };
declare const history: {
  readonly replaceState: (state: null, title: "", url: string) => void;
};

const link = invitedByLink(location.href);

if (link !== null) {
  history.replaceState(null, "", location.pathname);
  draft.write(link);
  welcoming.go("joining");
  void joined(link);
}
