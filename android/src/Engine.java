package io.github.midnitefox.kitclip;

import android.content.*;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import android.system.Os;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.*;
import java.util.zip.*;
import org.json.*;

// Each request owns its worker process. All I/O runs off the activity thread.
final class Engine {
    interface Progress { void show(String status); default void diagnostic(String line) {} }
    static final String EXTRACTOR="Could not read this source. A yt-dlp update may help.";
    static class Failure extends IOException {
        Failure(String message) { super(message); }
    }
    static final class Info {
        final String title;
        final double duration;
        final String[] heights;
        final boolean video, audio;
        final JSONObject meta;
        final double[] heat;
        final double peak;
        final long bytes;
        final double fps;
        String link="";
        File local;
        volatile File preview;
        volatile boolean original;
        Info(JSONObject data,JSONArray sizes)throws Exception{
            meta=data;
            if(Arrays.asList("is_live","is_upcoming","post_live").contains(meta.optString("live_status")))
                throw new Failure("Choose a recording instead of a live stream.");
            title=meta.optString("title","Kitclip");
            double length=meta.optDouble("duration",0);
            duration=Double.isFinite(length)&&length>=.01?length:0;
            TreeSet<Integer> sorted=new TreeSet<>(Collections.reverseOrder());
            for(int i=0;i<sizes.length();i++)if(sizes.optInt(i)>0)sorted.add(sizes.optInt(i));
            JSONArray formats=meta.optJSONArray("formats");
            boolean hasAudio=!"none".equals(meta.optString("acodec"));
            if(formats!=null)for(int i=0;i<formats.length();i++){
                JSONObject f=formats.getJSONObject(i);
                if(!"none".equals(f.optString("vcodec"))&&f.optInt("height")>0)sorted.add(f.getInt("height"));
                if(!"none".equals(f.optString("acodec")))hasAudio=true;
            }
            audio=hasAudio;
            video=!"none".equals(meta.optString("vcodec"))||!sorted.isEmpty();
            ArrayList<String> opts=new ArrayList<>();
            opts.add("Best available");
            for(int h:sorted)opts.add(h+"p");
            heights=opts.toArray(new String[0]);
            bytes=size(meta,duration);
            fps=meta.optDouble("fps",30)>0?meta.optDouble("fps",30):30;
            JSONArray bins=meta.optJSONArray("heatmap");
            heat=new double[bins==null?0:bins.length()];
            double best=0,at=-1;
            for(int i=0;i<heat.length;i++){
                JSONObject b=bins.getJSONObject(i);
                heat[i]=Math.min(1,Math.max(0,b.optDouble("value",0)));
                double mid=(b.optDouble("start_time",0)+b.optDouble("end_time",0))/2;
                if(heat[i]>best && mid>=0 && mid<duration){best=heat[i];at=mid;}
            }
            peak=at;
        }
        static long size(JSONObject f,double d){
            long n=f.optLong("filesize",f.optLong("filesize_approx",0));
            if(n==0)n=(long)(f.optDouble("tbr",0)*125*d);
            if(n==0 && f.optJSONArray("requested_formats")!=null){
                JSONArray a=f.optJSONArray("requested_formats");
                for(int i=0;i<a.length();i++){
                    JSONObject part=a.optJSONObject(i);
                    if(part==null)return 0;
                    long value=part.optLong("filesize",part.optLong("filesize_approx",(long)(part.optDouble("tbr",0)*125*d)));
                    if(value<=0)return 0;
                    n+=value;
                }
            }
            return n;
        }
        long estimate(Job job){
            if(job.text||job.h3)return 0;
            double d=job.end>0?job.end-job.start:duration;
            if(job.audio){
                if(job.container.equals("flac"))return 0;
                if(job.container.equals("wav"))return (long)(d*192000);
                return (long)(d*125*job.bitrate());
            }
            long size=bytes;
            if(job.quality.endsWith("p")){
                int h=Integer.parseInt(job.quality.replace("p",""));
                JSONArray all=meta.optJSONArray("formats");
                if(all!=null)for(int i=all.length()-1;i>=0;i--){
                    JSONObject f=all.optJSONObject(i);
                    if(f!=null&&f.optInt("height")==h){size=size(f,duration);break;}
                }
            }
            return duration>0?(long)(size*d/duration):size;
        }
    }

    static class Job {
        boolean audio,text,instrumental,fast,h3,metadata;
        Uri folder;
        String quality="Best available",container="mp4",name="";
        int rotation,rate,retries=2;
        double start,end;
        int bitrate(){return !instrumental&&quality.matches("(128|192|320) kbps")?Integer.parseInt(quality.split(" ")[0]):192;}
        String ext(){return text?"txt":instrumental?"mp3":h3?"mp4":container;}
    }

    final Context app;
    final File bin, runtime;
    private volatile Process active;
    private volatile Process primed;
    private volatile String prefix="";
    void setItem(int i,int total){prefix=(i+1)+" of "+total+"  ·  ";}
    private void note(String text){progress.show(prefix+text);}
    double total;
    String phase="Cutting video";
    private volatile boolean cancelled;
    final Progress progress;

    Engine(Context context, Progress progress) {
        app = context.getApplicationContext();
        bin = new File(app.getApplicationInfo().nativeLibraryDir);
        runtime = new File(app.getNoBackupFilesDir(),"engine");
        this.progress = progress;
    }

    void cancel() {
        cancelled = true;
        Process p = active;
        if (p!=null) p.destroy();
        p=primed;if(p!=null)p.destroy();
    }

    void check() throws Failure {
        if (cancelled) throw new Failure("Cancelled");
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] block = new byte[65536];
        for (int n; (n=in.read(block))>=0;) out.write(block,0,n);
    }

    static void clean(File path) {
        if (!Files.isSymbolicLink(path.toPath())) {
            File[] children = path.listFiles();
            if (children!=null) for (File f:children) clean(f);
        }
        path.delete();
    }

    private static File inside(File root, String relative) throws IOException {
        File dst = new File(root,relative);
        if (!dst.getCanonicalPath().startsWith(root.getCanonicalPath()+File.separator))
            throw new Failure("Invalid media package.");
        return dst;
    }

    private void unpack(String name, File root) throws Exception {
        JSONObject links;
        try (InputStream src=app.getAssets().open(name+".json")) {
            ByteArrayOutputStream buf=new ByteArrayOutputStream();
            copy(src,buf);
            links=new JSONObject(buf.toString("UTF-8"));
        }
        try (ZipInputStream zip=new ZipInputStream(new BufferedInputStream(app.getAssets().open(name+".zip")))) {
            for (ZipEntry entry; (entry=zip.getNextEntry())!=null;) {
                check();
                if (entry.isDirectory() || links.has(entry.getName())) continue;
                File dst=inside(root,entry.getName());
                dst.getParentFile().mkdirs();
                try (OutputStream out=new FileOutputStream(dst)) { copy(zip,out); }
                dst.setReadOnly();
            }
        }
        for (Iterator<String> it=links.keys(); it.hasNext();) {
            String path=it.next(), target=links.getString(path);
            File link=inside(root,path);
            inside(root,new File(path).getParent()+"/"+target);
            if (target.startsWith("/")) throw new Failure("Invalid media library.");
            Os.symlink(target, link.getPath());
        }
    }

    void prepare() throws Exception {
        synchronized (Engine.class) {
            check();
            File ready=new File(runtime, "ready-"+app.getPackageManager()
                    .getPackageInfo(app.getPackageName(),0).lastUpdateTime);
            if (ready.exists()) return;
            if (runtime.getParentFile().getUsableSpace()<260L*1024*1024)
                throw new Failure("Free at least 260 MB for the media tools.");
            progress.show("Preparing media tools…");
            clean(runtime);
            runtime.mkdirs();
            unpack("python", new File(runtime,"python"));
            unpack("ffmpeg", new File(runtime,"ffmpeg"));
            File script=new File(runtime,"yt-dlp");
            try (InputStream src=app.getAssets().open("yt-dlp"); OutputStream out=new FileOutputStream(script)) {
                copy(src,out);
            }
            if (!script.setReadOnly() || !ready.createNewFile()) throw new Failure("Could not prepare media tools.");
        }
    }

    List<String> run(String url,List<String> args,File work) throws Exception {
        return run(url,args,work,null);
    }
    private List<String> extractor(List<String> args)throws Exception{
        prepare();
        // A new process group lets cancellation stop the active encoder too.
        String start="import os,runpy,sys,signal;os.setsid();"
            +"signal.signal(signal.SIGTERM,lambda *_:os.killpg(0,signal.SIGKILL));"
            +"sys.argv.pop(0);runpy.run_path(sys.argv[0],run_name='__main__')";
        ArrayList<String> cmd=new ArrayList<>(Arrays.asList(
            bin+"/libpython.so","-B","-c",start,runtime+"/yt-dlp","--ignore-config",
            "--no-plugin-dirs","--no-cache-dir","--no-warnings",
            "--socket-timeout","20","--retries","2","--extractor-retries","1",
            "--no-color","--encoding","utf-8","--ffmpeg-location",bin+"/libffmpeg.so",
            "--js-runtimes","quickjs:"+bin+"/libqjs.so"));
        if(!args.contains("--yes-playlist"))Collections.addAll(cmd,"--no-playlist","--playlist-items","1");
        cmd.addAll(args);
        return cmd;
    }

    // Start Python and load the extractor while the user finds a link.
    // The batch input pipe stays empty until an explicit paste.
    void prime(){
        try{
            List<String> cmd=extractor(Arrays.asList("--dump-json","--no-progress","--batch-file","-"));
            Process p=builder(cmd,app.getCacheDir()).start();
            primed=p;
            if(cancelled)p.destroy();
        }catch(Exception ignored){}
    }
    List<String> run(String url,List<String> args,File work,JSONObject info) throws Exception {
        List<String> cmd=extractor(args);
        if(info!=null)Collections.addAll(cmd,"--load-info-json","-");
        else Collections.addAll(cmd,"--",url);
        return execute(cmd,work,info);
    }
    private ProcessBuilder builder(List<String> cmd,File work){
        ProcessBuilder builder=new ProcessBuilder(cmd).directory(work).redirectErrorStream(true);
        Map<String,String> env=builder.environment();
        env.put("PYTHONHOME",runtime+"/python/usr");
        env.put("HOME",work.getPath());
        env.put("TMPDIR",work.getPath());
        env.put("SSL_CERT_FILE",runtime+"/python/usr/etc/tls/cert.pem");
        env.put("LD_LIBRARY_PATH",runtime+"/python/usr/lib:"+runtime+"/ffmpeg/usr/lib:"+bin);
        env.put("PATH",bin+":"+env.get("PATH"));
        env.put("PYTHONUNBUFFERED","1");
        return builder;
    }
    List<String> execute(List<String> cmd,File work,JSONObject info)throws Exception{
        prepare();
        check();
        return read(builder(cmd,work).start(),cmd,info==null?null:info.toString());
    }
    private List<String> read(Process p,List<String> cmd,String payload)throws Exception{
        active=p;
        List<String> output=new ArrayList<>();
        String error=EXTRACTOR;
        try (BufferedReader in=new BufferedReader(new InputStreamReader(p.getInputStream(),StandardCharsets.UTF_8))) {
            check();
            try(OutputStream stdin=p.getOutputStream()){
                if(payload!=null)stdin.write(payload.getBytes(StandardCharsets.UTF_8));
            }
            for (String line; (line=in.readLine())!=null;) {
                check();
                if(line.startsWith("{")){output.add(line);continue;}
                if(line.startsWith("KIT:")){output.add(line.substring(4));continue;}
                if(line.startsWith("PROGRESS:")){note(line.substring(9).replaceAll("\\s+"," ").trim());continue;}
                if(line.startsWith("out_time_us=")){
                    if(total>0)try{note(phase+"  ·  "+Math.min(99,Math.round(Long.parseLong(line.substring(12))/10000.0/total))+"%");}catch(NumberFormatException ignored){}
                    continue;
                }
                progress.diagnostic(line);
                String msg=line.toLowerCase(Locale.ROOT);
                if (msg.contains("sign in") || msg.contains("login") || msg.contains("age-restricted") ||
                    msg.contains("log in") || msg.contains("protected tweet") || msg.contains("nsfwloggedout") ||
                    msg.contains("private video") || msg.contains("cookies") || msg.contains("requires authentication"))
                    error="This site requires sign-in or verification. Try a public link.";
                if (msg.contains("429") || msg.contains("too many requests")) error="Site rate limit. Try again later.";
                if (msg.contains("permission denied")) error="Check access to the download folder.";
                if (msg.contains("postprocessing") || msg.contains("ffmpeg exited")) error="Conversion failed. Try a different format.";
                if (msg.contains("404") || msg.contains("video unavailable")) error="This media is unavailable.";
                if (line.contains("No space left")) error="Not enough free space.";
                if (line.contains("Unsupported URL")) error="This link is unsupported.";
                if (line.contains("timed out")) error="Connection timed out. Try again.";
                if (line.contains("403")) error="The source refused this stream. Try another quality.";
                if (line.contains("Failed to resolve") || line.contains("No address associated"))
                    error="Could not connect. Check your network and retry.";
                if (line.contains("Requested format")) error="This quality is unavailable. Try Best available.";
            }
            int code=p.waitFor();
            check();
            if (code!=0) throw new Failure(cmd.get(0).endsWith("/libpython.so")?error:"Could not process this recording. Try another format.");
            return output;
        } finally {
            active=null;
            if (p.isAlive()) p.destroy();
        }
    }

    static String size(long bytes){
        if(bytes<=0)return "Unknown size";
        return String.format(Locale.ROOT,bytes>=1000000000?"%.2f GB":bytes>=1000000?"%.1f MB":"%.0f KB",
            bytes/(bytes>=1000000000?1e9:bytes>=1000000?1e6:1000.));
    }
    private static final String LOCAL="file";
    private static final String NET="http,https,tcp,tls";
    static boolean direct(String url){
        String path=Uri.parse(url).getPath();
        return path!=null&&path.toLowerCase(Locale.ROOT).matches(".*\\.(mp4|webm|mkv|m4v|mov|mp3|wav|ogg|flac|m4a)");
    }
    static boolean playlist(String link){
        Uri u=Uri.parse(link);
        String p=u.getPath();
        return u.getQueryParameter("list")!=null||(p!=null&&(p.endsWith("/playlist")||p.contains("/playlist/")||p.contains("/playlists/")||p.contains("/sets/")||p.contains("/album/")));
    }
    List<String> expand(String url)throws Exception{
        List<String> list=run(url,Arrays.asList("--yes-playlist","--flat-playlist","--ignore-errors","--simulate","--print","KIT:%(.{_type,url,webpage_url})j"),app.getCacheDir());
        ArrayList<String> links=new ArrayList<>();
        for(String line:list){
            JSONObject item=new JSONObject(line);
            String u=Core.paste(item.optString("url".equals(item.optString("_type"))?"url":"webpage_url",""));
            if(!u.isEmpty())links.add(u);
        }
        if(links.isEmpty())throw new Failure("No playable entries in this playlist.");
        return links;
    }
    Info inspect(String url)throws Exception{
        if(direct(url))try{
            JSONObject m=probe(url,false);
            m.put("title",Uri.parse(url).getLastPathSegment().replaceFirst("\\.[^.]+$","")).put("url",url);
            Info data=new Info(m,new JSONArray());
            if(data.duration>0){data.link=url;return data;}
        }catch(Exception ignored){check();}
        Process idle=primed;primed=null;
        List<String> lines;
        if(idle!=null&&idle.isAlive()){
            try{lines=read(idle,Collections.singletonList(bin+"/libpython.so"),url+"\n");}
            catch(IOException failure){
                check();if(failure instanceof Failure)throw failure;
                lines=run(url,Arrays.asList("--dump-json","--no-progress"),app.getCacheDir());
            }
        }else lines=run(url,Arrays.asList("--dump-json","--no-progress"),app.getCacheDir());
        if(lines.isEmpty())throw new Failure("No media found at this link.");
        JSONObject m=new JSONObject(lines.get(0));
        if(!(m.optDouble("duration")>0)){
            String direct=Preview.stream(m);
            if(!direct.isEmpty())try{
                JSONObject p=probe(direct,false);
                for(String key:new String[]{"duration","fps","vcodec","acodec","filesize"})
                    if(p.has(key)&&m.isNull(key))m.put(key,p.get(key));
            }catch(Exception ignored){check();}
        }
        Info data=new Info(m,new JSONArray());
        data.link=url;
        return data;
    }

    Info importFile(Uri uri,File dir)throws Exception{
        if(!"content".equals(uri.getScheme()))throw new Failure("Choose a video from Files.");
        String name="Local video";
        ContentResolver r=app.getContentResolver();
        try(android.database.Cursor c=r.query(uri,new String[]{android.provider.OpenableColumns.DISPLAY_NAME},null,null,null)){
            if(c!=null&&c.moveToFirst()&&c.getString(0)!=null)name=c.getString(0).replaceFirst("\\.[^.]+$","");
        }
        File file=new File(dir,"original.media");
        try(InputStream in=r.openInputStream(uri);OutputStream out=new FileOutputStream(file)){
            if(in==null)throw new Failure("Cannot open this file.");
            byte[] buf=new byte[65536];
            long n=0;
            for(int k;(k=in.read(buf))!=-1;){
                check();out.write(buf,0,k);n+=k;
                if(n%(4*1024*1024)<k){
                    progress.show("Opening file  ·  "+size(n));
                    if(dir.getUsableSpace()<32L*1024*1024)throw new Failure("Free some storage and try again.");
                }
            }
        }
        JSONObject m=probe(file.getPath(),true);
        Info data=new Info(m.put("title",name),new JSONArray());
        data.local=file;data.preview=file;data.original=true;
        return data;
    }
    // One startup per small batch. Match by original URL, even if an entry failed.
    Map<String,Info> many(List<String> links)throws Exception{
        Map<String,Info> result=new HashMap<>();
        ArrayList<String> remote=new ArrayList<>();
        for(String link:links)if(!direct(link))remote.add(link);
        if(remote.size()<2)return result;
        List<String> cmd=extractor(Arrays.asList("--dump-json","--no-progress","--ignore-errors","--batch-file","-"));
        try{
            for(String line:read(builder(cmd,app.getCacheDir()).start(),cmd,String.join("\n",remote)+"\n")){
                JSONObject meta=new JSONObject(line);String link=Core.paste(meta.optString("original_url",""));
                if(!remote.contains(link)||!(meta.optDouble("duration",0)>0))continue;
                Info m=new Info(meta,new JSONArray());m.link=link;result.put(link,m);
            }
        }catch(Exception ignored){check();}
        return result;
    }
    private JSONObject probe(String path,boolean local)throws Exception{
        prepare();
        ArrayList<String> cmd=new ArrayList<>(Arrays.asList(bin+"/libffprobe.so","-v","error","-protocol_whitelist",local?LOCAL:NET));
        if(local)Collections.addAll(cmd,"-format_whitelist","mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,mp3,wav,flac,aac");
        else Collections.addAll(cmd,"-rw_timeout","5000000");
        Collections.addAll(cmd,"-show_entries","format=duration,size:stream=codec_type,codec_name,width,height,avg_frame_rate,sample_aspect_ratio,nb_frames,sample_rate:stream_disposition=attached_pic:stream_side_data=rotation","-of","json=compact=1",path);
        ProcessBuilder pb=new ProcessBuilder(cmd);
        pb.environment().put("LD_LIBRARY_PATH",runtime+"/python/usr/lib:"+runtime+"/ffmpeg/usr/lib:"+bin);
        check();
        Process p=pb.redirectErrorStream(true).start(); active=p;
        try{
            ByteArrayOutputStream out=new ByteArrayOutputStream();
            try(InputStream in=p.getInputStream()){copy(in,out);}
            if(p.waitFor()!=0)throw new Failure("Could not read this recording.");
            JSONObject probe=new JSONObject(out.toString("UTF-8")), fmt=probe.getJSONObject("format");
            JSONObject m=new JSONObject().put("duration",fmt.optDouble("duration",0))
                .put("filesize",fmt.optLong("size",0)).put("vcodec","none").put("acodec","none");
            JSONArray streams=probe.getJSONArray("streams");
            for(int i=0;i<streams.length();i++){
                JSONObject s=streams.getJSONObject(i);
                if("audio".equals(s.optString("codec_type")))m.put("acodec",s.optString("codec_name")).put("sample_rate",s.optInt("sample_rate"));
                if(!"video".equals(s.optString("codec_type"))||!"none".equals(m.getString("vcodec")))continue;
                if(s.optJSONObject("disposition")!=null&&s.getJSONObject("disposition").optInt("attached_pic")!=0)continue;
                int w=s.optInt("width"),h=s.optInt("height");
                String[] sar=s.optString("sample_aspect_ratio").split(":");
                if(sar.length==2&&Integer.parseInt(sar[0])>0&&Integer.parseInt(sar[1])>0)w=(int)Math.round(w*(double)Integer.parseInt(sar[0])/Integer.parseInt(sar[1]));
                JSONArray side=s.optJSONArray("side_data_list");
                if(side!=null)for(int k=0;k<side.length();k++)if(Math.abs(side.getJSONObject(k).optInt("rotation"))%180==90){int tmp=w;w=h;h=tmp;break;}
                m.put("width",w).put("height",h).put("vcodec",s.optString("codec_name")).put("frames",s.optInt("nb_frames"));
                String[] fps=s.optString("avg_frame_rate").split("/");
                if(fps.length==2&&Double.parseDouble(fps[1])>0)m.put("fps",Double.parseDouble(fps[0])/Double.parseDouble(fps[1]));
            }
            if(m.getString("vcodec").equals("none")&&m.getString("acodec").equals("none"))throw new Failure("This file contains no video or audio.");
            return m;
        }finally{active=null;if(p.isAlive())p.destroy();}
    }

    void ff(File dir,List<String> args)throws Exception{
        ArrayList<String> cmd=new ArrayList<>(Arrays.asList(bin+"/libffmpeg.so","-nostdin","-y","-v","error",
            "-threads","2","-filter_threads","1","-nostats","-progress","pipe:1"));
        cmd.addAll(args);
        execute(cmd,dir,null);
    }
    private final Map<String,Boolean> encoders=new HashMap<>();
    private boolean hardware(int w,int h){
        if(Math.min(w,h)<1080||Math.max(w,h)>4096)return false;
        if(encoders.containsKey("avc"))return encoders.get("avc");
        try{
            for(android.media.MediaCodecInfo codec:new android.media.MediaCodecList(android.media.MediaCodecList.REGULAR_CODECS).getCodecInfos()){
                if(!codec.isEncoder()||!codec.isHardwareAccelerated())continue;
                for(String type:codec.getSupportedTypes())if(type.equalsIgnoreCase("video/avc")){
                    encoders.put("avc",true);return true;
                }
            }
        }catch(RuntimeException ignored){}
        return false;
    }
    private File convert(File file,File dir,Job j,double offset,double len,String ext)throws Exception{
        JSONObject meta=probe(file.getPath(),true);
        if(j.audio&&"none".equals(meta.getString("acodec")))throw new Failure("No audio track found.");
        if(!j.audio&&"none".equals(meta.getString("vcodec")))throw new Failure("No video track found.");
        int w=meta.optInt("width"),h=meta.optInt("height");
        boolean gpu=!j.audio&&!j.h3&&!j.fast&&hardware(w,h);
        File out=new File(dir,"result."+ext);
        total=len;
        for(;;){
            ArrayList<String> args=new ArrayList<>(Arrays.asList("-protocol_whitelist",LOCAL,"-ss",number(offset),"-i",file.getPath()));
            if(len>0)Collections.addAll(args,"-t",number(len));
            Collections.addAll(args,"-map_metadata",j.metadata?"0":"-1","-map_chapters","-1");
            int count=(int)Math.round(len*24);
            if(j.h3){
                if(count<56||count>345||count%17!=5||Math.abs(len-count/24.)>.00001)throw new Failure("Select a valid H3 range.");
                int[] dims=Core.fit(j.rotation%180==0?w:h,j.rotation%180==0?h:w);
                if(dims==null)throw new Failure("Cannot determine video dimensions.");
                String rotate=j.rotation==90?"transpose=clock,":j.rotation==180?"hflip,vflip,":j.rotation==270?"transpose=cclock,":"";
                String vf="fps=24:start_time=0:round=near:eof_action=pass,trim=end_frame="+count+","+rotate+
                    "scale="+dims[2]+":"+dims[3]+":flags=lanczos,setsar=1,pad="+dims[0]+":"+dims[1]+":(ow-iw)/2:(oh-ih)/2:black,format=yuv420p";
                Collections.addAll(args,"-map","0:V:0","-map","0:a:0?","-vf",vf,"-fps_mode","cfr","-c:v","libx264","-crf","16","-preset","veryfast","-threads:v","2",
                    "-c:a","aac","-ar","32000","-ac","2","-b:a","192k","-movflags","+faststart");
            }else if(j.audio){
                Collections.addAll(args,"-map","0:a:0","-vn","-c:a",ext.equals("mp3")?"libmp3lame":ext.equals("flac")?"flac":"pcm_s16le");
                if(ext.equals("mp3"))Collections.addAll(args,"-b:a",j.bitrate()+"k");
            }else{
                Collections.addAll(args,"-map","0:V:0","-map","0:a?");
                if(j.fast)Collections.addAll(args,"-c","copy","-avoid_negative_ts","make_zero");
                else{
                    if(gpu)Collections.addAll(args,"-c:v","h264_mediacodec","-b:v",Math.max(w,h)>2000?"14M":"6M");
                    else Collections.addAll(args,"-c:v","libx264","-pix_fmt","yuv420p","-vf","pad=ceil(iw/2)*2:ceil(ih/2)*2","-preset","veryfast","-crf","18","-threads:v","2");
                    Collections.addAll(args,"-c:a","aac","-b:a","192k");
                }
            }
            phase=j.h3?"Encoding H3":j.audio?"Encoding audio":gpu?"Encoding with hardware":"Saving clip";
            note(phase+"…");args.add(out.getPath());
            try{
                ff(dir,args);
                if(out.length()==0)throw new Failure("Empty output.");
                if(j.h3){
                    JSONObject v=probe(out.getPath(),true);
                    if(v.optInt("frames")!=count || v.optDouble("fps")!=24 || v.optInt("width")%32!=0||v.optInt("height")%32!=0
                        ||Math.min(v.getInt("width"),v.getInt("height"))>704||Math.max(v.getInt("width"),v.getInt("height"))>1280
                        ||!"h264".equals(v.optString("vcodec"))||(!"none".equals(meta.optString("acodec"))&&v.optInt("sample_rate")!=32000))
                        throw new Failure("H3 output check failed. Try a different range.");
                }
                return out;
            }catch(Failure e){
                check();if(!gpu)throw e;gpu=false;encoders.put("avc",false);progress.show("Retrying on CPU…");
            }
        }
    }
    static String number(double v){return String.format(Locale.ROOT,"%.8f",v);}
    static void addFormat(List<String> args,String q){
        String f=q.matches("[0-9]+p")?"[height="+q.substring(0,q.length()-1)+"]":"";
        Collections.addAll(args,"-f","bv"+f+"+ba/b"+f+"/bv"+f);
    }
    File transfer(File dir,Info media,Job j,String ext,boolean audio)throws Exception{
        boolean clip=j.end>0;
        int height=j.quality.matches("[0-9]+p")?Integer.parseInt(j.quality.replace("p","")):media.meta.optInt("height");
        int width=media.meta.optInt("width");
        boolean gpu=clip&&!j.h3&&!j.fast&&!audio&&hardware(width,height);
        String encode="ffmpeg_o:-threads 2 -loglevel error -progress pipe:2 -nostats";
        String accelerated=encode+" -c:v h264_mediacodec -b:v "+(Math.max(width,height)>2000?"14M":"6M");
        total=clip?j.end-j.start:media.duration; phase="Cutting clip";
        ArrayList<String> args=new ArrayList<>(Arrays.asList("--no-simulate","--newline","--progress","--progress-delta","0.3",
            "--progress-template","download:PROGRESS:Downloading  %(progress._percent_str)s  ·  %(progress._downloaded_bytes_str)s  ·  %(progress._speed_str)s  ·  %(progress._eta_str)s left",
            "--print","before_dl:PROGRESS:"+(clip?"Seeking to clip…":"Starting transfer…"),"--print","post_process:PROGRESS:Finishing file…",
            "--print","after_move:KIT:%(filepath)s","-o",new File(dir,"clip.%(ext)s").getPath()));
        if(audio){
            Collections.addAll(args,"-f","ba/b","-x","--audio-format",ext);
            if("mp3".equals(ext))Collections.addAll(args,"--audio-quality",j.bitrate()+"K");
        }else{
            // Prefer a single seekable stream for an explicit resolution.
            if(clip&&j.quality.matches("[0-9]+p")){
                String f="[height="+height+"]";
                Collections.addAll(args,"-f","b"+f+"[protocol=https][ext=mp4]/bv"+f+"+ba/b"+f+"/bv"+f);
            }else addFormat(args,j.quality);
            Collections.addAll(args,"--merge-output-format",ext,"--remux-video",ext,"-S","res,proto:https,vcodec:h264,acodec:aac");
        }
        if(j.metadata&&!j.h3)args.add("--embed-metadata");
        if(clip){
            Collections.addAll(args,"--download-sections","*"+number(j.start)+"-"+number(j.end),
                "--downloader-args","ffmpeg_i:-rw_timeout 15000000 -timeout 15000000","--downloader-args",
                gpu?accelerated:encode+(j.h3?" -preset veryfast -crf 12":""));
            if(!j.fast||audio||j.h3)args.add("--force-keyframes-at-cuts");
        }else{
            if(j.rate>0)Collections.addAll(args,"--limit-rate",j.rate+"M");
            Collections.addAll(args,"--retries",""+j.retries,"--fragment-retries",""+j.retries);
        }
        note("Connecting to source…");
        List<String> result;
        JSONObject cache=media.meta.has("extractor_key")?media.meta:null;
        for(;;){
            try{result=run(media.link,args,dir,cache);break;}
            catch(Failure e){
                check();
                if(gpu){
                    gpu=false;args.set(args.indexOf(accelerated),encode);note("Retrying on CPU…");
                }else if(cache!=null){cache=null;note("Refreshing stream links…");}
                else throw e;
                if(!args.contains("--force-overwrites"))Collections.addAll(args,"--force-overwrites","--no-continue");
            }
        }
        if(result.isEmpty())throw new Failure("No file returned.");
        File file=new File(result.get(result.size()-1)).getCanonicalFile();
        if(!dir.getCanonicalFile().equals(file.getParentFile())||!file.getName().equals("clip."+ext)||file.length()==0)
            throw new Failure("Could not save this format.");
        return file;
    }
    File render(Info m,File dir,Job j)throws Exception{
        check();
        boolean audio=j.audio||j.text||j.instrumental;
        boolean tool=j.text||j.instrumental;
        double d=j.end>0?j.end-j.start:m.duration;
        if(j.end>0&&(j.start<0||d<=0||j.end>m.duration+.001))throw new Failure("Check the clip range.");
        File src=m.local;
        if(src==null&&m.preview!=null&&m.original&&j.end>0&&!j.metadata&&!j.fast&&!audio&&j.quality.equals("Best available"))src=m.preview;
        if(tool){
            if(!m.audio)throw new Failure("No audio track.");
            if(src==null)src=transfer(dir,m,j,"flac",true);
            if(d<=0)d=probe(src.getPath(),true).getDouble("duration");
            return AudioTools.create(this,src,dir,j,m.local==null?0:j.start,d);
        }
        if(src!=null)try{return convert(src,dir,j,j.start,d,j.ext());}
        catch(Failure ex){check();if(m.local!=null)throw ex;note("Retrying from source…");}
        File result=transfer(dir,m,j,j.ext(),audio);
        return j.h3?convert(result,dir,j,0,d,"mp4"):result;
    }

    File export(File dir,String url,boolean audio,String quality,double start,double end,boolean precise)throws Exception{
        return render(inspect(url),dir,basic("",audio,quality,start,end,precise));
    }
    private Job basic(String title,boolean audio,String q,double a,double b,boolean precise){
        Job j=new Job();j.name=title;j.audio=audio;j.quality=q;j.start=a;j.end=b;j.fast=!precise;j.container=audio?"mp3":"mp4";return j;
    }
    Uri save(String url,String title,boolean audio,String quality,double a,double b,boolean precise)throws Exception{
        return save(inspect(url),basic(title,audio,quality,a,b,precise));
    }
    Uri save(Info m,Job j)throws Exception{
        File work=Files.createTempDirectory(app.getCacheDir().toPath(),"export-").toFile();
        try{
            File file=render(m,work,j);check();note("Saving file…");
            String stem=(j.name.isEmpty()?m.title:j.name).replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]"," ").trim();
            if(stem.isEmpty())stem="Kitclip";
            stem=stem.substring(0,stem.offsetByCodePoints(0,Math.min(72,stem.codePointCount(0,stem.length()))));
            String ext=j.ext();
            if(stem.toLowerCase(Locale.ROOT).endsWith("."+ext))stem=stem.substring(0,stem.length()-ext.length()-1);
            if(j.end>0&&j.name.isEmpty())stem+=String.format(Locale.ROOT," [%.2f-%.2f]",j.start,j.end);
            if(j.h3)stem+="_H3";if(j.instrumental)stem+=" - Instrumental";
            String mime=ext.equals("txt")?"text/plain":ext.equals("mp4")?"video/mp4":ext.equals("mkv")?"video/x-matroska":
                ext.equals("wav")?"audio/wav":ext.equals("flac")?"audio/flac":"audio/mpeg";
            ContentResolver resolver=app.getContentResolver();
            ContentValues values=new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME,stem+"."+ext);
            values.put(MediaStore.MediaColumns.MIME_TYPE,mime);
            values.put(MediaStore.MediaColumns.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS+"/Kitclip");
            values.put(MediaStore.MediaColumns.IS_PENDING,1);
            Uri uri;
            if(j.folder==null)uri=resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,values);
            else{
                try{
                    Uri parent=android.provider.DocumentsContract.buildDocumentUriUsingTree(j.folder,
                        android.provider.DocumentsContract.getTreeDocumentId(j.folder));
                    uri=android.provider.DocumentsContract.createDocument(resolver,parent,mime,stem+"."+ext);
                }catch(Exception invalid){throw new Failure("Choose a writable folder in Save to.");}
            }
            if(uri==null)throw new Failure("Could not create a download.");
            try{
                try(InputStream in=new FileInputStream(file);OutputStream out=resolver.openOutputStream(uri)){
                    if(out==null)throw new Failure("Could not write the download.");
                    byte[] buf=new byte[65536];
                    for(int n;(n=in.read(buf))>=0;){check();out.write(buf,0,n);}
                }
                check();values.clear();values.put(MediaStore.MediaColumns.IS_PENDING,0);
                if(j.folder==null&&resolver.update(uri,values,null,null)!=1)throw new Failure("Could not publish download.");
                return uri;
            }catch(Exception e){
                if(j.folder==null)resolver.delete(uri,null,null);
                else android.provider.DocumentsContract.deleteDocument(resolver,uri);
                throw e;
            }
        }finally{clean(work);}
    }
}
