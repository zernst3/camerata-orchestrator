import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.toFixed(2), d.toLocaleString()); });
