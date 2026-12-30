const { Server } = require("socket.io");
const io = new Server(1);
exports.tell = (k, o) => io.emit(names[k], JSON.stringify({ at: 1, data: o }));
