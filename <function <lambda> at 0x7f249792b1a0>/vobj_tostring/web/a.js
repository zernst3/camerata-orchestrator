import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.toString(), d.a, d.hasOwnProperty("a")); });
