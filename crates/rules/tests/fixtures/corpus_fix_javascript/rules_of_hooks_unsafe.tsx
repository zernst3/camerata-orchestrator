import { use } from "react";
import { ThemeContext } from "./theme";

export function Divider({ visible }: { visible: boolean }) {
  if (visible) {
    try {
      const theme = use(ThemeContext);
      return <hr className={theme} />;
    } catch {
      return <hr />;
    }
  }
  return null;
}
