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
// A four-second mono recording with silence followed by three different
// levels. The audio-only format is separate from the regular video fixture.
const audio=Buffer.alloc(44+4*16000*2);
audio.write('RIFF'); audio.writeUInt32LE(audio.length-8,4); audio.write('WAVEfmt ',8);
audio.writeUInt32LE(16,16); audio.writeUInt16LE(1,20); audio.writeUInt16LE(1,22);
audio.writeUInt32LE(16000,24); audio.writeUInt32LE(32000,28);
audio.writeUInt16LE(2,32); audio.writeUInt16LE(16,34);
audio.write('data',36); audio.writeUInt32LE(audio.length-44,40);
for(let n=0;n<64000;n++) {
  const amplitude=[0,400,4000,24000][Math.floor(n/16000)];
  audio.writeInt16LE(Math.round(amplitude*Math.sin(n*Math.PI/20)),44+2*n);
}
let retries=0;
const server = http.createServer((req,res)=>{
  if(['/levels.wav','/pending.wav','/invalid.wav','/recover.wav','/slow.wav'].includes(req.url)){
    const failed=req.url==='/invalid.wav' || (req.url==='/recover.wav' && retries++===0);
    const body=failed ? Buffer.from('invalid'):audio;
    res.writeHead(200,{'Content-Type':'audio/wav','Content-Length':body.length});
    res.write(body.subarray(0,4));
    if(req.url==='/pending.wav'||req.url==='/slow.wav') {
      const timer=setTimeout(()=>res.end(body.subarray(4)),req.url==='/slow.wav'?13000:1800);
      res.on('close',()=>clearTimeout(timer));
    } else res.end(body.subarray(4));
    return;
  }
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
  // Give each run a private temp root so tests can check waveform cleanup.
  env.TEMP=env.TMP=env.KITCLIP_TEST_TEMP=path.resolve(folder);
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
