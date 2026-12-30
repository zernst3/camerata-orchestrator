import { io } from "socket.io-client";
const socket = io();
socket.on("PAID", (raw) => { const d = JSON.parse(raw); show(d.data.total); });
