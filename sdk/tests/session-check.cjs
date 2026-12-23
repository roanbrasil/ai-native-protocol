const {Session} = require(process.argv[2]);
const peer = {host:"127.0.0.1", port:Number(process.argv[4]), ca:require("fs").readFileSync(process.argv[3])};
const code = Number(process.argv[5]);
(async () => {
  const limit = await Session.discover(peer,code);
  const session = await Session.connect(peer,code,true);
  try {
    if (session.limit !== limit) throw Error("limit");
    await session.send(42,await session.receive(42));
  } finally { session.close(); }
})();
