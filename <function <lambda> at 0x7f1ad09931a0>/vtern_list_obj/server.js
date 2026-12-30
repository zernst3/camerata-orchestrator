const { Server } = require("socket.io");
const io = new Server(1);
io.emit("note", ok ? [1] : { rows: [1] });
