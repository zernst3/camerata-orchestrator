import { io } from "socket.io-client";
const socket = io();
socket.on("note", (d) => { _.forEach(d, show); show(_.first(d)); });
