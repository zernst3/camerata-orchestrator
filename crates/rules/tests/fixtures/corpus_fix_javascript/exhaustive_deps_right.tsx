import { useEffect, useEffectEvent } from "react";
import { connect } from "./chat";

export function Room({ roomId, theme }: { roomId: string; theme: string }) {
  const onConnected = useEffectEvent(() => {
    console.info(`connected with the ${theme} theme`);
  });

  useEffect(() => {
    const connection = connect(roomId);
    connection.on("connected", () => onConnected());
    return () => connection.close();
  }, [roomId]);

  return <h1>{roomId}</h1>;
}
