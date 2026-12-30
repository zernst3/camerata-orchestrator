const { Server } = require("socket.io");
const io = new Server(1);
const old = io.emit; io.emit = (n, m) => old.call(io, n, { ...m, total: 1 });
exports.tell = (k) => io.emit(names[k], { id: 1, at: 2 });
