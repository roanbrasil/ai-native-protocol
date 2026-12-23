const assert = require("node:assert/strict");
const fs = require("node:fs");
const { Directory } = require(process.argv[2]);
const [cert,key,ca,port,fingerprint] = process.argv.slice(3);
const peer = {
  host:"127.0.0.1", port:Number(port), cert:fs.readFileSync(cert),
  key:fs.readFileSync(key), ca:fs.readFileSync(ca), fingerprint
};

(async () => {
  const {Checkpoints} = require(require("node:path").join(require("node:path").dirname(process.argv[2]),"checkpoints.js"));
  const [helper,db,validator,path] = process.argv.slice(8);
  const cursor = new Checkpoints(helper,db,validator,"source");
  const data = fs.readFileSync(path);
  assert.equal(await cursor.pending(data),1);
  assert.equal(await cursor.acknowledge(data),1);
  assert.equal(await cursor.pending(data),0);
  const directory = new Directory({north:peer});
  assert.deepEqual(directory.find("java",5),[]);
  const refresh = directory.refresh();
  assert.equal(refresh,directory.refresh());
  assert.deepEqual(await refresh,[]);
  assert.deepEqual(directory.find("java",4),[]);
  assert.deepEqual(directory.find("java",5),[{agent:"north",price:5}]);
  let offer = await directory.quote("north","typescript-1","java",5);
  assert.equal(offer.usd_cents,5);
  await assert.rejects(directory.accept(offer,4),/budget/);
  await assert.rejects(directory.accept({...offer,capability:"other"},5),/rejected/);
  offer = await directory.counter(offer, 1);
  assert.equal(offer.usd_cents,3);
  const receipts = await Promise.all([directory.accept(offer,5),directory.accept(offer,5)]);
  assert.deepEqual(receipts,[offer.id,offer.id]);
  const invalid = new Directory({north:{...peer,fingerprint:"0".repeat(64)}});
  assert.deepEqual(await invalid.refresh(),["north"]);
  console.log("TypeScript to Python market mTLS passed");
})();
