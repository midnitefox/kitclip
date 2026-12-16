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
        Info(JSONObject meta, JSONArray sizes) throws Exception {
            if (Arrays.asList("is_live","is_upcoming","post_live").contains(meta.optString("live_status")))
                throw new Failure("Live video is unavailable. Choose a recording.");
            title = meta.optString("title", "Kitclip");
            double length = meta.optDouble("duration", 0);
            duration = Double.isFinite(length) && length >= .01 ? length : 0;
            TreeSet<Integer> sorted = new TreeSet<>(Collections.reverseOrder());
            for (int i=0; i<sizes.length(); i++) if (sizes.optInt(i)>0) sorted.add(sizes.optInt(i));
            video = !"none".equals(meta.optString("vcodec")) || !sorted.isEmpty();
            audio = !"none".equals(meta.optString("acodec")) || !video;
            ArrayList<String> options = new ArrayList<>();
            options.add("Best available");
            for (int h : sorted) options.add(h+"p");
            heights = options.toArray(new String[0]);
        }
    }

    private final Context app;
    private final File bin, runtime;
    private volatile Process active;
    private volatile boolean cancelled;
    private final Progress progress;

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
    }

    private void check() throws Failure {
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

    private List<String> run(String url, List<String> args, File work) throws Exception {
        prepare();
        // A new process group lets cancellation stop the active encoder too.
        String start="import os,runpy,sys,signal;os.setsid();"
            +"signal.signal(signal.SIGTERM,lambda *_:os.killpg(0,signal.SIGKILL));"
            +"sys.argv.pop(0);runpy.run_path(sys.argv[0],run_name='__main__')";
        ArrayList<String> cmd=new ArrayList<>(Arrays.asList(
            bin+"/libpython.so","-B","-c",start,runtime+"/yt-dlp","--ignore-config",
            "--no-playlist","--playlist-items","1","--no-cache-dir","--no-warnings",
            "--socket-timeout","20","--retries","2","--extractor-retries","1",
            "--no-color","--encoding","utf-8","--ffmpeg-location",bin+"/libffmpeg.so",
            "--js-runtimes","quickjs:"+bin+"/libqjs.so"));
        cmd.addAll(args);
        cmd.add("--");
        cmd.add(url);
        ProcessBuilder builder=new ProcessBuilder(cmd).directory(work).redirectErrorStream(true);
        Map<String,String> env=builder.environment();
        env.put("PYTHONHOME",runtime+"/python/usr");
        env.put("HOME",work.getPath());
        env.put("TMPDIR",work.getPath());
        env.put("SSL_CERT_FILE",runtime+"/python/usr/etc/tls/cert.pem");
        env.put("LD_LIBRARY_PATH",runtime+"/python/usr/lib:"+runtime+"/ffmpeg/usr/lib:"+bin);
        env.put("PATH",bin+":"+env.get("PATH"));
        env.put("PYTHONUNBUFFERED","1");
        check();
        Process p=builder.start();
        active=p;
        List<String> output=new ArrayList<>();
        String error=EXTRACTOR;
        try (BufferedReader in=new BufferedReader(new InputStreamReader(p.getInputStream(),StandardCharsets.UTF_8))) {
            check();
            for (String line; (line=in.readLine())!=null;) {
                check();
                if (line.startsWith("KIT:")) output.add(line.substring(4));
                else progress.diagnostic(line);
                if (line.startsWith("PROGRESS:")) progress.show("Downloading  "+line.substring(9).trim());
                if (line.startsWith("KIT:") || line.startsWith("PROGRESS:")) continue;
                String msg=line.toLowerCase(Locale.ROOT);
                if (msg.contains("sign in") || msg.contains("login") || msg.contains("age-restricted") ||
                    msg.contains("private video") || msg.contains("cookies") || msg.contains("requires authentication"))
                    error="This post requires sign-in.";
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
            if (code!=0) throw new Failure(error);
            return output;
        } finally {
            active=null;
            if (p.isAlive()) p.destroy();
        }
    }

    Info inspect(String url) throws Exception {
        List<String> lines=run(url,Arrays.asList("--simulate","--print",
            "KIT:%(.{title,duration,live_status,vcodec,acodec,url})j","--print","KIT:%(formats.:.height)j"),
            app.getCacheDir());
        if (lines.size()!=2) throw new Failure("No media found at this link.");
        JSONObject meta=new JSONObject(lines.get(0));
        if (!(meta.optDouble("duration")>0)) {
            String direct=Core.paste(meta.optString("url",""));
            if (!direct.isEmpty()) probe(direct,meta);
        }
        return new Info(meta,lines.get(1).startsWith("[")?
                new JSONArray(lines.get(1)):new JSONArray());
    }

    private void probe(String url,JSONObject data) throws Failure {
        check();
        ProcessBuilder builder=new ProcessBuilder(bin+"/libffprobe.so","-v","error","-protocol_whitelist",
                "http,https,tcp,tls","-rw_timeout","6500000","-show_entries",
                "format=duration:stream=codec_type","-of","json",url).redirectErrorStream(true);
        builder.environment().put("LD_LIBRARY_PATH",runtime+"/python/usr/lib:"+runtime+"/ffmpeg/usr/lib:"+bin);
        try {
            Process p=builder.start();
            active=p;
            try (InputStream in=p.getInputStream()){
                check();
                ByteArrayOutputStream buffer=new ByteArrayOutputStream();
                copy(in,buffer);
                if(p.waitFor()!=0)return;
                JSONObject result=new JSONObject(buffer.toString("UTF-8"));
                data.put("duration",result.getJSONObject("format").getDouble("duration"));
                JSONArray streams=result.getJSONArray("streams");
                boolean video=false, audio=false;
                for(int i=0;i<streams.length();i++){
                    String codec=streams.getJSONObject(i).optString("codec_type");
                    video|="video".equals(codec);audio|="audio".equals(codec);
                }
                if(!video)data.put("vcodec","none");
                if(!audio)data.put("acodec","none");
            } finally {active=null;if(p.isAlive())p.destroy();}
        } catch(Exception ignored){check();} // Unknown duration still permits a full download.
    }

    File export(File work, String url, boolean audio, String quality, double start, double end,
                boolean precise) throws Exception {
        List<String> args=new ArrayList<>(Arrays.asList("--no-simulate","--newline","--progress",
            "--progress-delta","0.5","--progress-template","download:PROGRESS:%(progress._percent_str)s",
            "--print","after_move:KIT:%(filepath)s","-o",new File(work,"clip.%(ext)s").getPath()));
        if (audio) {
            String bitrate=quality.matches("(128|192|320) kbps") ? quality.split(" ")[0] : "192";
            Collections.addAll(args,"-f","ba/b","-x","--audio-format","mp3","--audio-quality",bitrate+"K");
        } else {
            String filter=quality.matches("[0-9]+p") ? "[height="+quality.substring(0,quality.length()-1)+"]" : "";
            String normal="bv"+filter+"+ba/b"+filter+"/bv"+filter;
            // Prefer a single seekable stream at the requested height for short clips.
            String combined="b"+filter+"[protocol=https][ext=mp4]";
            String selection=end>0 && !filter.isEmpty()? combined+"/"+normal : normal;
            Collections.addAll(args,"-f",selection,
                "--merge-output-format","mp4","--remux-video","mp4","-S","res,proto:https,vcodec:h264,acodec:aac");
        }
        if (end>0) {
            if (start<0 || end<=start) throw new Failure("Check the clip range.");
            Collections.addAll(args,"--download-sections",String.format(Locale.ROOT,"*%.3f-%.3f",start,end),
                "--downloader-args","ffmpeg_i:-rw_timeout 15000000 -timeout 15000000","--downloader-args","ffmpeg_o:-threads 2 -loglevel error");
            if (precise || audio) args.add("--force-keyframes-at-cuts");
        }
        List<String> out=run(url,args,work);
        if (out.isEmpty()) throw new Failure("Could not save this format.");
        File result=new File(out.get(out.size()-1)).getCanonicalFile();
        if (!work.getCanonicalFile().equals(result.getParentFile()) || result.length()<=0 ||
                !result.getName().equals(audio?"clip.mp3":"clip.mp4"))
            throw new Failure("Export did not produce the requested format.");
        return result;
    }

    Uri save(String url, String title, boolean audio, String quality, double start, double end,
             boolean precise) throws Exception {
        File work=Files.createTempDirectory(app.getCacheDir().toPath(),"export-").toFile();
        try {
            File file=export(work,url,audio,quality,start,end,precise);
            check();
            progress.show("Saving…");
            String stem=title.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]"," ").trim();
            if (stem.isEmpty()) stem="Kitclip";
            stem=stem.substring(0,stem.offsetByCodePoints(0,Math.min(56,stem.codePointCount(0,stem.length()))));
            ContentResolver resolver=app.getContentResolver();
            ContentValues row=new ContentValues();
            row.put(MediaStore.MediaColumns.DISPLAY_NAME,stem+(audio?".mp3":".mp4"));
            row.put(MediaStore.MediaColumns.MIME_TYPE,audio?"audio/mpeg":"video/mp4");
            row.put(MediaStore.MediaColumns.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS+"/Kitclip");
            row.put(MediaStore.MediaColumns.IS_PENDING,1);
            Uri uri=resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,row);
            if (uri==null) throw new Failure("Could not create a download.");
            try {
                try (InputStream src=new FileInputStream(file); OutputStream dst=resolver.openOutputStream(uri)) {
                    if (dst==null) throw new Failure("Could not write the download.");
                    byte[] buf=new byte[65536];
                    for (int n; (n=src.read(buf))>=0;) { check(); dst.write(buf,0,n); }
                }
                check();
                row.clear();
                row.put(MediaStore.MediaColumns.IS_PENDING,0);
                if (resolver.update(uri,row,null,null)!=1) throw new Failure("Could not publish the download.");
                return uri;
            } catch (Exception e) {
                resolver.delete(uri,null,null);
                throw e;
            }
        } finally { clean(work); }
    }
}
