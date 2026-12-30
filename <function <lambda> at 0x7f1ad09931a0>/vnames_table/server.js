const { Server } = require("socket.io");
const io = new Server(1);
const N = { a: "PAID" };
exports.tell = (k) => io.emit(N[k], { id: 1, total: 2 });
