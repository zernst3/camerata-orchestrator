import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { for (const x of d) show(x); });
