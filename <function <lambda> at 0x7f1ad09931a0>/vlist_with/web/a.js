import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.with(0, 1), d.toSpliced(0, 1)); });
