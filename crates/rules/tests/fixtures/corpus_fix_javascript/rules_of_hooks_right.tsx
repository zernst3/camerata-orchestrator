import { use } from "react";
import { ThemeContext } from "./theme";

export function Divider({ visible }: { visible: boolean }) {
  if (visible) {
    const theme = use(ThemeContext);
    return <hr className={theme} />;
  }
  return null;
}
