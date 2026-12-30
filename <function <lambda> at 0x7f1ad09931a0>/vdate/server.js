const { Server } = require("socket.io");
const io = new Server(1);
io.emit("note", new Date());
