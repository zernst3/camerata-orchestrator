import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { const all = Array.isArray(d) ? d : d.rows; show(all); });
