import { createContext, useContext, type ReactNode } from "react";
import { Navigate } from "react-router-dom";
import { useApi } from "./useApi";

export interface Me {
  id: string;
  email: string;
  name: string;
  phone: string | null;
  birthday: string | null;
  role: "member" | "coach" | "office";
  credit_cents: number;
  newsletter: boolean;
  unread: number;
}

interface MeValue {
  me: Me;
  reload: () => void;
}

const MeContext = createContext<MeValue | null>(null);

/** Loads who is signed in. Without a session it leads to the sign-in page. */
export function MeProvider({ children }: { children: ReactNode }) {
  const { data, problem, reload } = useApi<Me>("/me");
  if (problem) return <Navigate to="/login" replace />;
  if (!data) return <p className="soft">One moment...</p>;
  return <MeContext value={{ me: data, reload }}>{children}</MeContext>;
}

export function useMe(): MeValue {
  const value = useContext(MeContext);
  if (!value) throw new Error("useMe is used outside of MeProvider");
  return value;
}
