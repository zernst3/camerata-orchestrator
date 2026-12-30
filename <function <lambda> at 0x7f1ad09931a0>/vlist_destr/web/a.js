import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { const [x, y] = d; show(x, y); });
