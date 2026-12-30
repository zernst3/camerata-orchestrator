const { Server } = require("socket.io");
const io = new Server(1);
exports.tell = (k, o) => io.emit(names[k], o);
tell("a", { total: 1 });
