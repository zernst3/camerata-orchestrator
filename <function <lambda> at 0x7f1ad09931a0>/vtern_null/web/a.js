import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { if (!d) return; show(d.text); });
