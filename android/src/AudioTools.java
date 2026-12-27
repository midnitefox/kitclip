package io.github.midnitefox.kitclip;

import java.io.*;
import java.net.*;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.*;
import org.json.JSONObject;

// The APK supplies the executables. Only verified model data is installed on demand.
final class AudioTools {
    static final String ASR="sherpa-onnx-whisper-tiny", MUSIC="sherpa-onnx-spleeter-2stems-fp16";
    static final String SPEECH_SHA="c46116994e539aa165266d96b325252728429c12535eb9d8b6a2b10f129e66b1";
    static final String MUSIC_SHA="d54561979bd2e08a51e7dbd99ac36bb47564e089eefd403636dbca93e811bba2";
    static File folder(android.content.Context app,boolean speech){
        return new File(app.getNoBackupFilesDir(),speech?ASR:MUSIC);
    }
    static File ensure(Engine e,boolean speech)throws Exception{
        File dest=folder(e.app,speech);
        if(dest.isDirectory())return dest;
        long max=speech?117000000:36000000;
        if(dest.getParentFile().getUsableSpace()<max*2+64000000)throw new Engine.Failure("Free space for the offline model.");
        File tmp=Files.createTempDirectory(dest.getParentFile().toPath(),"model-").toFile();
        File pack=new File(tmp,"pack.bz2");
        try{
            URL url=new URL("https://github.com/k2-fsa/sherpa-onnx/releases/download/"+
                (speech?"asr-models/":"source-separation-models/")+dest.getName()+".tar.bz2");
            HttpURLConnection c=(HttpURLConnection)url.openConnection();
            c.setConnectTimeout(15000);c.setReadTimeout(20000);
            MessageDigest md=MessageDigest.getInstance("SHA-256");
            e.progress.show("Downloading offline model…");
            try(InputStream in=c.getInputStream();OutputStream out=new FileOutputStream(pack)){
                if(!"https".equals(c.getURL().getProtocol()))throw new IOException();
                byte[] b=new byte[65536];long got=0,last=0;
                for(int n;(n=in.read(b))!=-1;){
                    e.check();got+=n;if(got>max)throw new IOException();
                    out.write(b,0,n);md.update(b,0,n);
                    if(got-last>500000){last=got;e.progress.show("Offline model  ·  "+Engine.size(got)+"  ·  "+got*100/max+"%");}
                }
            }finally{c.disconnect();}
            StringBuilder hash=new StringBuilder();
            for(byte b:md.digest())hash.append(String.format(Locale.ROOT,"%02x",b&255));
            if(!hash.toString().equals(speech?SPEECH_SHA:MUSIC_SHA))throw new Engine.Failure("Model verification failed.");
            e.progress.show("Preparing offline model…");
            String script="import tarfile,sys,os,shutil\nos.mkdir('parts')\nfiles=set(sys.argv[2:])\n"+
                "with tarfile.open('pack.bz2','r|bz2') as z:\n for m in z:\n  p,_,n=m.name.partition('/')\n"+
                "  if p==sys.argv[1] and n in files and m.isfile():\n   with z.extractfile(m) as src,open('parts/'+n,'xb') as dst:shutil.copyfileobj(src,dst)\n   files.remove(n)\nassert not files\n";
            List<String> args=new ArrayList<>(Arrays.asList(e.bin+"/libpython.so","-B","-c",script,dest.getName()));
            if(speech)Collections.addAll(args,"tiny-tokens.txt","tiny-encoder.int8.onnx","tiny-decoder.int8.onnx");
            else Collections.addAll(args,"vocals.fp16.onnx","accompaniment.fp16.onnx");
            e.execute(args,tmp,null);
            if(!new File(tmp,"parts").renameTo(dest))throw new IOException();
            return dest;
        }catch(Exception ex){
            e.check();throw new Engine.Failure("Could not install the offline model. Check storage and network.");
        }finally{Engine.clean(tmp);}
    }
    static File create(Engine e,File source,File dir,Engine.Job j,double start,double length)throws Exception{
        boolean speech=j.text;
        File model=ensure(e,speech);
        StringBuilder words=new StringBuilder();
        File out=new File(dir,speech?"transcript.txt":"instrumental.mp3");
        double chunk=speech?25:30;e.total=0;
        try(Writer manifest=new OutputStreamWriter(new FileOutputStream(new File(dir,"tracks.txt")),"UTF-8")){
            for(int i=0;i*chunk<length-.005;i++){
                e.check();
                double at=i*chunk,len=Math.min(chunk,length-at);
                e.progress.show((speech?"Transcribing":"Removing vocals")+"  ·  "+(int)(at*100/length)+"%");
                e.ff(dir,Arrays.asList("-protocol_whitelist","file","-ss",Engine.number(start+at),"-i",source.getPath(),"-t",Engine.number(len),
                    "-map","0:a:0","-ac",speech?"1":"2","-ar",speech?"16000":"44100","chunk.wav"));
                if(new File(dir,"chunk.wav").length()<=80)break;
                if(speech){
                    List<String> results=e.execute(Arrays.asList(e.bin+"/libspeech.so","--print-args=false","--num-threads=1",
                        "--whisper-encoder="+model+"/tiny-encoder.int8.onnx","--whisper-decoder="+model+"/tiny-decoder.int8.onnx",
                        "--tokens="+model+"/tiny-tokens.txt","chunk.wav"),dir,null);
                    for(String line:results){
                        String text=new JSONObject(line).optString("text").trim();
                        if(!text.isEmpty())words.append(text).append('\n');
                    }
                }else{
                    e.execute(Arrays.asList(e.bin+"/libseparate.so","--print-args=false","--num-threads=1",
                        "--spleeter-vocals="+model+"/vocals.fp16.onnx","--spleeter-accompaniment="+model+"/accompaniment.fp16.onnx",
                        "--input-wav=chunk.wav","--output-vocals-wav=v.wav","--output-accompaniment-wav=a.wav"),dir,null);
                    e.ff(dir,Arrays.asList("-i","a.wav","-t",Engine.number(len),"-c:a","flac",i+".flac"));
                    manifest.write("file '"+i+".flac'\n");
                }
            }
        }
        if(speech){
            if(words.length()==0)throw new Engine.Failure("No speech detected.");
            Files.write(out.toPath(),words.toString().getBytes("UTF-8"));
        }else{
            e.total=length;e.phase="Encoding MP3";
            e.ff(dir,Arrays.asList("-protocol_whitelist","file","-f","concat","-safe","1","-i","tracks.txt",
                "-t",Engine.number(length),"-c:a","libmp3lame","-b:a","192k",out.getPath()));
        }
        return out;
    }
}
