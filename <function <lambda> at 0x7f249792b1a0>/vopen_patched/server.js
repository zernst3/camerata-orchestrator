const { Server } = require("socket.io");
const io = new Server(1);
exports.tell = (k) => { const m = { id: 1, at: 2 }; fill(m); io.emit(names[k], m); };
