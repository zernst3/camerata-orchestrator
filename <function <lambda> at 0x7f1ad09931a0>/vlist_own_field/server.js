const { Server } = require("socket.io");
const io = new Server(1);
io.emit("note", Object.assign([1], { total: 1 }));
