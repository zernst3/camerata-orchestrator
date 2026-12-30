import { io } from "socket.io-client";
const socket = io();
socket.on("PAID", (d) => show(d.total));
