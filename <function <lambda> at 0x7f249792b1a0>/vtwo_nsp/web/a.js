import { io } from "socket.io-client";
const socket = io();
const b = io("/b");
b.on("PAID", (d) => show(d.total));
