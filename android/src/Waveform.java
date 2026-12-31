package io.github.midnitefox.kitclip;

import android.content.Context;
import android.os.Process;
import java.io.File;
import java.nio.file.Files;
import java.util.Arrays;
import org.json.JSONArray;
import org.json.JSONObject;

// The audio download lives only for the duration of the measurement.
final class Waveform implements Engine.Progress {
    private static final long LIMIT=40L*1024*1024;
    private static final String KEY="lavfi.astats.Overall.RMS_level=";
    final Engine reader;
    private float[] values;
    private int used;

    Waveform(Context context){reader=new Engine(context,this);}
    @Override public void show(String ignored){}
    @Override public void diagnostic(String line){
        if(values==null||used>=values.length||!line.startsWith(KEY))return;
        float level=0;
        try{
            float db=Float.parseFloat(line.substring(KEY.length()));
            if(Float.isFinite(db))level=(float)Math.pow(10,Math.min(0,db)/20.);
        }catch(NumberFormatException ignored){} // Silence is reported as -inf.
        values[used++]=level;
    }
    static java.util.List<String> tracks(Engine.Info info){
        JSONArray formats=info.meta.optJSONArray("formats");
        java.util.Map<String,Long> sizes=new java.util.LinkedHashMap<>();
        for(int i=0;formats!=null&&i<formats.length();i++){
            JSONObject f=formats.optJSONObject(i);
            if(f==null||f.optBoolean("has_drm")||!"none".equals(f.optString("vcodec"))||
                "none".equals(f.optString("acodec"))||
                !f.optString("protocol").matches("https?|http_dash_segments|m3u8(_native)?"))continue;
            String key=f.optString("format_id","");
            if(!key.matches("[a-zA-Z0-9_.-]+"))continue;
            long bytes=Engine.Info.size(f,info.duration);
            if(bytes<=0)bytes=(long)(f.optDouble("abr",0)*125*info.duration);
            if(bytes>LIMIT)continue;
            sizes.put(key,bytes>0?bytes:LIMIT+1);
        }
        java.util.List<String> ids=new java.util.ArrayList<>(sizes.keySet());
        ids.sort(java.util.Comparator.comparingLong(sizes::get));
        if(ids.isEmpty()&&!info.video&&info.bytes<=LIMIT)ids.add("b");
        return ids.subList(0,Math.min(ids.size(),3));
    }

    float[] analyze(Engine.Info info,boolean retry)throws Exception{
        if(info.local!=null)return read(info,info.local,null);
        Engine.Info source=info;
        if(retry&&info.meta.has("extractor_key")){
            try{
                Engine.Info fresh=reader.inspect(info.link);
                if(Math.abs(fresh.duration-info.duration)<=1.5)source=fresh;
            }catch(Exception ex){reader.check();}
        }
        for(String id:tracks(source)){
            reader.check();
            try{
                float[] result=read(source,null,id);
                if(result!=null)return result;
            }catch(Exception ex){reader.check();}
        }
        // A small progressive file may be the only available source of audio.
        if(retry&&info.preview==null&&source.video&&source.bytes>0&&source.bytes<=LIMIT&&source.duration<=240)
            return read(source,null,"b");
        return null;
    }

    float[] read(Engine.Info info,File source,String format)throws Exception{
        Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND);
        reader.check();
        File dir=Files.createTempDirectory(reader.app.getCacheDir().toPath(),"wave-").toFile();
        try{
            if(source==null){
                if(format==null||dir.getUsableSpace()<LIMIT)return null;
                source=new File(dir,"levels.media");
                reader.run(info.link,Arrays.asList("--no-simulate","--no-playlist","--quiet","--no-progress",
                    "--socket-timeout","30","--retries","1","--fragment-retries","1","--abort-on-unavailable-fragments",
                    "--max-filesize",Long.toString(LIMIT),"--limit-rate","6M","--no-continue",
                    "-f",format,"-o",source.getPath()),dir,info.meta.has("extractor_key")?info.meta:null);
                if(source.length()<=0||source.length()>LIMIT)return null;
            }
            reader.check();
            double samples=Math.ceil(info.duration*48000);
            int block=Math.max(96,(int)Math.ceil(samples/4096));
            if(block>1048576)return null;
            used=0;
            values=new float[(int)Math.ceil(samples/block)];
            String filter="aresample=48000:async=1:first_pts=0,asetnsamples=n="+block+
                ":p=0,astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=RMS_level,ametadata=mode=print:key="+KEY.substring(0,KEY.length()-1)+":file=-";
            reader.ff(dir,Arrays.asList("-protocol_whitelist","file","-format_whitelist","mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,flac,mp3,wav",
                "-t",Engine.number(info.duration),"-i",source.getPath(),"-map","0:a:0","-vn","-sn","-dn","-af",filter,"-f","null","-"));
            return used>0?values:null;
        }finally{Engine.clean(dir);}
    }
}
