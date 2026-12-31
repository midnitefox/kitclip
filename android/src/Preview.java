package io.github.midnitefox.kitclip;

import android.graphics.*;
import android.media.MediaMetadataRetriever;
import android.os.*;
import java.io.*;
import java.net.*;
import java.nio.file.Files;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;

// One private source, one decoder queue. A new request invalidates old callbacks.
final class Preview {
    interface Display { void update(); }
    final Engine.Info info;
    final Bitmap[] tiles=new Bitmap[12];
    final Engine engine;
    final Display display;
    final Handler ui=new Handler(Looper.getMainLooper());
    final ExecutorService worker;
    final File dir;
    final LinkedHashMap<String,Bitmap> frames=new LinkedHashMap<>(10,.75f,true);
    final String remote;
    volatile boolean closed,ready;
    volatile long serial;
    Bitmap poster;
    String position="";
    private Runnable pending;

    Preview(Engine.Info data,Engine engine,File dir,ExecutorService executor,Display display){
        this.info=data;this.engine=engine;this.dir=dir;this.worker=executor;
        this.display=display;remote=stream(data.meta);
    }

    static JSONObject format(JSONObject meta){
        JSONArray formats=meta.optJSONArray("formats");
        JSONObject best=null;int top=-99999;
        if(formats!=null)for(int i=0;i<formats.length();i++){
            JSONObject f=formats.optJSONObject(i);
            if(f==null||f.optBoolean("has_drm")||"none".equals(f.optString("vcodec"))||
                !"mp4".equals(f.optString("ext"))||!f.optString("protocol").matches("https?"))continue;
            int h=f.optInt("height");
            int score=(!"none".equals(f.optString("acodec"))?5000:0)+(h<=720?1000:0)
                +(f.optString("vcodec").startsWith("avc")?500:0)+Math.min(1080,h);
            if("sd".equals(f.optString("format_id"))&&meta.optDouble("duration")>60)score+=2000;
            if("TikTok".equals(meta.optString("extractor_key"))&&f.optString("url").equals(meta.optString("url")))score+=10000;
            if(score>=top){top=score;best=f;}
        }
        return best;
    }
    static String stream(JSONObject m){
        JSONObject f=format(m);
        return Core.paste((f==null?m:f).optString("url",""));
    }

    private volatile Waveform meter;
    float[] levels;
    float reveal;
    boolean waveFailed;
    private boolean videoPrepared, triedPreview;
    private android.animation.ValueAnimator animator;

    // Keep completion, fallback and explicit retry on the UI thread. The
    // active reader owns one attempt and is cancelled on source change.
    private void measure(boolean retry,File cached){
        if(closed||!info.audio||meter!=null||levels!=null)return;
        Waveform wave=new Waveform(engine.app);
        meter=wave;
        new Thread(()->{
            if(closed)return;
            float[] result=null;
            try{
                result=cached==null?wave.analyze(info,retry):wave.read(info,cached,null);
            }catch(Exception ignored){} // Hand the failure back to the timeline.
            float[] data=result;
            ui.post(()->{
                if(closed||meter!=wave)return;
                meter=null;
                if(data==null){fallback();return;}
                levels=data;
                if(!android.animation.ValueAnimator.areAnimatorsEnabled()){reveal=1;display.update();return;}
                animator=android.animation.ValueAnimator.ofFloat(0,1);
                animator.setDuration(380);
                animator.addUpdateListener(a->{reveal=(float)a.getAnimatedValue();display.update();});
                animator.start();
            });
        },"clip-audio").start();
    }
    private void fallback(){
        if(closed||!info.audio||!videoPrepared||meter!=null||levels!=null||waveFailed)return;
        if(!triedPreview&&info.local==null&&info.preview!=null){
            triedPreview=true;
            measure(false,info.preview);
        }else{
            waveFailed=true;
            display.update();
        }
    }
    private void prepared(){
        if(videoPrepared||closed)return;
        videoPrepared=true;fallback();
    }
    void retryAudio(){
        if(!waveFailed||closed||meter!=null)return;
        waveFailed=false;triedPreview=false;
        measure(true,null);display.update();
    }
    void begin(){
        videoPrepared=!info.video;
        if(info.audio)measure(false,null);
        if(!info.video)return;
        worker.execute(()->{
            try{
                if(info.local==null){
                    String image=Core.paste(info.meta.optString("thumbnail",""));
                    if(image.startsWith("https://")){
                        try{Bitmap b=picture(image,1024);if(b!=null)publish(b,-1);}catch(Exception ignored){}
                    }
                    engine.check();
                    if(storyboards()){ready=true;return;}
                    if(info.preview==null&&info.duration<=240&&info.duration>0)cache();
                }
                engine.check();ready=true;ui.post(this::prepared);
                if(info.preview!=null){
                    MediaMetadataRetriever r=new MediaMetadataRetriever();
                    try{
                        r.setDataSource(info.preview.getPath());
                        for(int i=0;i<tiles.length;i++){
                            engine.check();
                            Bitmap b=r.getScaledFrameAtTime((long)(1e6*info.duration*(i+.5)/tiles.length),
                                info.duration>24?MediaMetadataRetriever.OPTION_CLOSEST_SYNC:MediaMetadataRetriever.OPTION_CLOSEST,i==0?640:192,i==0?360:108);
                            if(b!=null)publish(b,i);
                        }
                    }finally{r.release();}
                }else if(!remote.isEmpty()){
                    int fail=0;
                    for(int i=0;i<tiles.length&&fail<2;i++){
                        engine.check();
                        try{Bitmap b=grab(info.duration*(i+.5)/tiles.length,false);
                            if(b==null)fail++;else{publish(b,i);fail=0;}
                        }catch(Exception ex){fail++;}
                    }
                }
            }catch(Exception ignored){}finally{ready=true;ui.post(()->{if(!closed){prepared();display.update();}});}
        });
    }

    private void publish(Bitmap b,int i){
        ui.post(()->{
            if(closed)return;
            if(i>=0)tiles[i]=b;
            if(poster==null)poster=b;
            display.update();
        });
    }
    private Bitmap picture(String url,int dimension)throws Exception{
        HttpURLConnection c=(HttpURLConnection)new URL(url).openConnection();
        c.setConnectTimeout(3500);c.setReadTimeout(4500);
        try(InputStream input=c.getInputStream();ByteArrayOutputStream out=new ByteArrayOutputStream()){
            byte[] buf=new byte[16384];
            for(int n;(n=input.read(buf))>=0;){
                engine.check();if(out.size()+n>4194304)return null;out.write(buf,0,n);
            }
            byte[] bytes=out.toByteArray();
            BitmapFactory.Options opt=new BitmapFactory.Options();opt.inJustDecodeBounds=true;
            BitmapFactory.decodeByteArray(bytes,0,bytes.length,opt);
            opt.inJustDecodeBounds=false;opt.inSampleSize=1;
            while(Math.max(opt.outWidth,opt.outHeight)/opt.inSampleSize>dimension)opt.inSampleSize*=2;
            return BitmapFactory.decodeByteArray(bytes,0,bytes.length,opt);
        }finally{c.disconnect();}
    }
    private boolean storyboards(){
        try{
            JSONArray all=info.meta.optJSONArray("formats");if(all==null)return false;
            JSONObject best=null;int score=Integer.MAX_VALUE;
            for(int i=0;i<all.length();i++){
                JSONObject f=all.getJSONObject(i);JSONArray pages=f.optJSONArray("fragments");
                if(!"mhtml".equals(f.optString("ext"))||pages==null||pages.length()==0||f.optBoolean("has_drm"))continue;
                int v=(pages.length()+1)/2*500+Math.abs(160-f.optInt("width"));
                if(v<score){score=v;best=f;}
            }
            if(best==null)return false;
            int rows=best.getInt("rows"),cols=best.getInt("columns");
            if(rows<=0||cols<=0||rows>32||cols>32)return false;
            JSONArray pages=best.getJSONArray("fragments");
            int page=-1;double start=0,stop=0;Bitmap sheet=null;
            for(int i=0;i<tiles.length;i++){
                engine.check();double t=info.duration*(i+.5)/tiles.length;
                while(t>=stop){start=stop;stop+=pages.getJSONObject(++page).getDouble("duration");sheet=null;}
                if(sheet==null){
                    String u=Core.paste(pages.getJSONObject(page).optString("url",""));
                    if(!u.startsWith("https://"))return false;
                    sheet=picture(u,2048);
                }
                if(sheet==null)return false;
                int cell=Math.min(rows*cols-1,(int)((t-start)*best.getDouble("fps")));
                int w=sheet.getWidth()/cols,h=sheet.getHeight()/rows;
                publish(Bitmap.createBitmap(sheet,cell%cols*w,cell/cols*h,w,h),i);
            }
            return true;
        }catch(Exception ignored){return false;}
    }
    private void cache()throws Exception{
        if(remote.isEmpty()||dir.getUsableSpace()<80000000)return;
        JSONObject f=format(info.meta);
        if((f==null?info.bytes:f.optLong("filesize",0))>41943040)return;
        String id=f==null?"b":f.optString("format_id","b");
        if(!id.matches("[a-zA-Z0-9_.-]+"))return;
        File data=new File(dir,"preview.mp4");
        try{
            engine.run(info.link,Arrays.asList("--no-simulate","--quiet","--no-progress","--retries","0",
                "--max-filesize","41943040","--limit-rate","6M","--force-overwrites","--no-continue",
                "-f",id,"-o",data.getPath()),dir,info.meta.has("extractor_key")?info.meta:null);
            if(data.length()<=0||data.length()>41943040)return;
            MediaMetadataRetriever r=new MediaMetadataRetriever();
            try{
                r.setDataSource(data.getPath());
                long ms=Long.parseLong(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION));
                if(Math.abs(ms/1000.-info.duration)>1.5)return;
                info.original=remote.equals(info.meta.optString("url"))&&!info.meta.has("requested_formats");
                info.preview=data;
            }finally{r.release();}
        }catch(Exception ex){engine.check();}
    }

    private Bitmap grab(double t,boolean end)throws Exception{
        boolean local=info.preview!=null;
        if(!local&&remote.isEmpty())return null;
        File image=new File(dir,"frame.jpg");
        List<String> args=new ArrayList<>(Arrays.asList("-protocol_whitelist",local?"file":"http,https,tcp,tls"));
        if(!local)Collections.addAll(args,"-rw_timeout","4500000");
        double start=end?Math.max(0,t-.6):t;
        String vf=end?"settb=AVTB,trim=end="+Engine.number(t-start)+",":"";
        Collections.addAll(args,"-ss",Engine.number(start),"-i",local?info.preview.getPath():remote,
            "-frames:v","1","-map","0:V:0","-an","-vf",vf+"scale=480:270:force_original_aspect_ratio=decrease"+(end?",reverse":""),
            "-threads:v","1",image.getPath());
        try{engine.ff(dir,args);return BitmapFactory.decodeFile(image.getPath());}finally{image.delete();}
    }

    void seek(double t,boolean end){
        String key=Double.toString(t)+(end?"e":"s");long token=++serial;
        if(pending!=null)ui.removeCallbacks(pending);
        Bitmap cached=frames.get(key);
        if(cached!=null){poster=cached;display.update();return;}
        pending=()->worker.execute(()->{
            if(token!=serial||closed)return;
            try{
                Bitmap frame=grab(t,end);
                if(frame==null)return;
                ui.post(()->{
                    if(closed||token!=serial)return;
                    frames.put(key,frame);
                    if(frames.size()>8)frames.remove(frames.keySet().iterator().next());
                    poster=frame;display.update();
                });
            }catch(Exception ignored){}
        });
        ui.postDelayed(pending,55);
    }
    void close(){
        closed=true;serial++;engine.cancel();
        if(animator!=null)animator.cancel();
        if(meter!=null)meter.reader.cancel();
        if(pending!=null)ui.removeCallbacks(pending);
    }
}
