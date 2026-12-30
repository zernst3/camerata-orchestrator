const { Server } = require("socket.io");
const io = new Server(1);
io.of("/a").emit(names[k], { id: 1, nick: 2 });
io.of("/b").emit("PAID", { total: 1 });
