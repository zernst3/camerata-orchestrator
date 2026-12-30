import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.reduce((x, y) => x + y, 0), d.reduceRight(f)); });
