/* A private loopback origin for the native window and media integration tests.
   Generates twelve seconds of synthetic video and sound, then removes the fixture. */
const {spawnSync, spawn} = require('node:child_process');
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
// Optional test executable in a portable folder. Isolate it from installed
// media tools to check that all runtime dependencies come from that folder.
const testExe = process.argv[3] && path.resolve(process.argv[3]);
const generator = testExe ? path.join(path.dirname(testExe),'bin','ffmpeg.exe') : 'ffmpeg';
const folder = fs.mkdtempSync('target/fixture-');
const file = folder+'/synthetic.mp4';
const make = spawnSync(generator, ['-loglevel','error','-f','lavfi','-i','testsrc2=size=320x180:rate=25',
  '-f','lavfi','-i','sine=frequency=440','-t','12','-threads','1','-c:v','libx264','-preset','ultrafast',
  '-c:a','aac','-movflags','+faststart',file],{stdio:'inherit',windowsHide:true});
if (make.status!==0) throw Error('FFmpeg could not make the fixture');
const size = fs.statSync(file).size;
const server = http.createServer((req,res)=>{
  if (req.url==='/playlist') {
    const host='http://127.0.0.1:'+server.address().port;
    const items=[1,2].map(n=>'<item><title>Pattern '+n+'</title><enclosure url="'+host+'/synthetic.mp4?id='+n+'" type="video/mp4" length="'+size+'"/></item>');
    res.writeHead(200,{'Content-Type':'application/rss+xml'});
    res.end('<?xml version="1.0"?><rss version="2.0"><channel><title>Patterns</title>'+items.join('')+'</channel></rss>');
    return;
  }
  if (!['/synthetic.mp4','/synthetic','/slow.mp4'].includes(req.url.split('?')[0])) {res.writeHead(404).end();return;}
  const range = req.headers.range?.match(/^bytes=(\d+)-(\d*)/);
  const start = +(range?.[1] || 0), end = +(range?.[2] || (size-1));
  if (start>=size) {res.writeHead(416).end();return;}
  const headers = {'Content-Type':'video/mp4','Content-Length':end-start+1,'Accept-Ranges':'bytes'};
  if(range) headers['Content-Range']='bytes '+start+'-'+end+'/'+size;
  res.writeHead(range?206:200,headers);
  if (req.method==='HEAD') res.end();
  else if (req.url==='/slow.mp4') setTimeout(()=>{if(!res.destroyed)fs.createReadStream(file,{start,end}).pipe(res);},450);
  else fs.createReadStream(file,{start,end}).pipe(res);
});
server.listen(0,'127.0.0.1',()=>{
  const filter=process.argv[2]??'fixture_';
  const args=testExe?[filter]:['test','--release','--locked',filter,'--'];
  const env={...process.env,KITCLIP_FIXTURE:'http://127.0.0.1:'+server.address().port+'/synthetic.mp4'};
  if(testExe){
    for(const key of Object.keys(env)) if(key.toLowerCase()==='path') delete env[key];
    env.Path=path.join(process.env.SystemRoot,'System32');
  }
  const child=spawn(testExe??'cargo',[...args,'--ignored','--nocapture','--test-threads=1'],{
    windowsHide:true,stdio:'inherit',env
  });
  child.once('close',code=>{
    process.exitCode=code??1;
    server.close();
    fs.unlinkSync(file);
    fs.rmdirSync(folder);
  });
});
