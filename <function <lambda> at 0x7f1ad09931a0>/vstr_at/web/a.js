import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { show(d.at(0), d.normalize(), d.trimEnd(), d.matchAll(x), d.codePointAt(0), d.anchor); });
