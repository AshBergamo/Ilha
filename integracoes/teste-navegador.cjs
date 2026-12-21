const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const path = require('node:path');
const {createHash} = require('node:crypto');
const base = path.join(__dirname,'navegador');
const manifest = JSON.parse(fs.readFileSync(path.join(base,'manifest.json'),'utf8'));
const id=createHash('sha256').update(Buffer.from(manifest.key,'base64')).digest('hex').slice(0,32).replace(/./g,d=>String.fromCharCode(97+parseInt(d,16)));
assert.equal(id,'glhgabkphcdjdmnijngijfmpijicfdpi');
let data=[],values=[];
const listen={addListener(){}};
const chrome = {
  downloads: {
    onCreated:listen,onChanged:listen,onErased:listen,
    async search(filter){return data.filter(d=>filter.id == null || filter.id===d.id)}
  },
  runtime: {connectNative(name){
    assert.equal(name,'br.obsidiana.ilha');
    return {onDisconnect:listen,onMessage:listen,postMessage(n){values.push(n)}};
  }}
};
const ctx=vm.createContext({chrome,setTimeout(){},clearTimeout(){}});
vm.runInContext(fs.readFileSync(path.join(base,'worker.js'),'utf8'),ctx);
(async()=>{
  await new Promise(setImmediate);
  const a={id:1,totalBytes:200,bytesReceived:104,state:'in_progress'};
  data=[a,{...a,id:5,incognito:true,bytesReceived:0}];
  await ctx.refresh();
  data=[a,{...a,id:2,totalBytes:100,bytesReceived:16}];
  await ctx.refresh();
  data=[{...a,totalBytes:-1}];await ctx.refresh();
  data=[{...a,state:'interrupted'}];await ctx.refresh();
  data=[a];await ctx.refresh();
  data=[{...a,state:'complete'}];await ctx.refresh();
  assert.deepEqual(values,[52,40,102,101,52,100]);
  console.log('Extensão com API simulada · ID, anônimo excluído, dois downloads agregados, total desconhecido, interrupção e conclusão passaram.');
})();