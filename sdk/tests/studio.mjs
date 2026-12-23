// Load the real Studio handler. Replace only the outbound model call.
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";
const {liveStudio} = await import(pathToFileURL(process.argv[2]));
globalThis.fetch = async (url) => {
  if (url !== "http://127.0.0.1:11434/api/generate") throw Error("unexpected provider");
  return new Response('{"response":"fixture","done":true,"eval_count":1}\n');
};
const studio = liveStudio();
const server = createServer((req,res) => {
  if (req.url !== "/api/live" || req.headers["x-aide-token"] !== "fixture") {
    res.writeHead(403).end();
    return;
  }
  void studio.handle(req,res);
});
server.listen(0,"127.0.0.1",()=>console.log(server.address().port));
