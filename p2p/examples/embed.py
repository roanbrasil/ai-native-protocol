import http.client,json
c=http.client.HTTPConnection("127.0.0.1",11434,timeout=90)
c.request("POST","/api/embed",json.dumps({"model":"bge-m3:latest","input":["Quem pode revisar uma alteração no código?","Review source code changes and find programming errors.","Translate a legal document into French."]}),{"Content-Type":"application/json"})
r=c.getresponse()
assert r.status==200,r.status
for vector in json.load(r)["embeddings"]:
 print(*vector)
