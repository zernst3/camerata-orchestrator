import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.slice(0, 10)); });
