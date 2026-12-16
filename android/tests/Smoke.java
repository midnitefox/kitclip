package io.github.midnitefox.kitclip;

import android.app.*;
import android.content.*;
import android.graphics.*;
import android.net.Uri;
import android.os.Bundle;
import android.view.*;
import android.widget.TextView;
import java.io.*;
import java.nio.file.Files;

// Compiled only into --test builds for a disposable Android emulator.
public final class Smoke extends Instrumentation {
    private String scenario;
    private String diagnostic="";
    private final Bundle report=new Bundle();

    @Override public void onCreate(Bundle args) {
        super.onCreate(args);
        scenario=args==null?null:args.getString("scenario");
        start();
    }

    private static void require(boolean ok,String label) {
        if(!ok)throw new AssertionError(label);
    }
    private static View find(View v,String text) {
        if(v instanceof TextView && text.contentEquals(((TextView)v).getText()))return v;
        if(v instanceof ViewGroup) {
            ViewGroup group=(ViewGroup)v;
            for(int i=0;i<group.getChildCount();i++){
                View candidate=find(group.getChildAt(i),text);
                if(candidate!=null)return candidate;
            }
        }
        return null;
    }

    private void screen(String url) throws Exception {
        Intent intent=new Intent(getTargetContext(),Main.class).setAction(Intent.ACTION_SEND)
                .setType("text/plain").putExtra(Intent.EXTRA_TEXT,"A sample ("+url+").")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        require(url.equals(Main.shared(intent)),"share URL");
        Activity activity=startActivitySync(intent);
        View view=activity.getWindow().getDecorView();
        boolean[] ready={false};
        for(int i=0;i<240 && !ready[0];i++){
            Thread.sleep(200);
            runOnMainSync(()->ready[0]=find(view,"Download video")!=null);
        }
        require(ready[0],"shared link did not load");
        runOnMainSync(()->{
            Timeline t=view.findViewWithTag("timeline");
            float edge=16*t.getResources().getDisplayMetrics().density;
            long now=android.os.SystemClock.uptimeMillis();
            for(double sec:new double[]{2.4,17.4}){
                float x=edge+(t.getWidth()-2*edge)*(float)(sec/t.duration);
                for(int action:new int[]{MotionEvent.ACTION_DOWN,MotionEvent.ACTION_MOVE,MotionEvent.ACTION_UP}){
                    float pos=action==MotionEvent.ACTION_DOWN?(sec<10?edge:t.getWidth()-edge):x;
                    MotionEvent event=MotionEvent.obtain(now,now+10,action,pos,t.getHeight()/2f,0);
                    t.dispatchTouchEvent(event);event.recycle();
                }
            }
        });
        // A previous session can have saved any of the three themes.
        String[] names={"Dark","Light","Mocha"};
        java.util.HashSet<String> seen=new java.util.HashSet<>();
        for(int cycle=0;cycle<names.length;cycle++){
            String[] current={null};
            runOnMainSync(()->{for(String n:names)if(find(view,n)!=null) current[0]=n;});
            String name=current[0];
            require(name!=null && seen.add(name),"theme transition");
            boolean[] range={false};
            runOnMainSync(()->range[0]=find(view,"00:15.00 selected")!=null && find(view,"Download clip")!=null);
            require(range[0],"dragged range lost in "+name);
            waitForIdleSync();
            Thread.sleep(300);
            Bitmap bmp=Bitmap.createBitmap(view.getWidth(),view.getHeight(),Bitmap.Config.ARGB_8888);
            runOnMainSync(()->view.draw(new Canvas(bmp)));
            try(OutputStream f=new FileOutputStream(new File(getTargetContext().getFilesDir(),name+".png"))){
                bmp.compress(Bitmap.CompressFormat.PNG,100,f);
            }
            bmp.recycle();
            runOnMainSync(()->find(view,name).performClick());
        }
        waitForIdleSync();
        runOnMainSync(activity::finish);
    }

    @Override public void onStart(){
        Context app=getTargetContext();
        boolean live="youtube".equals(scenario);
        String url=live?"https://www.youtube.com/watch?v=aqz-KE-bpKQ":"http://127.0.0.1:8769/fixture.mp4";
        try {
            require("01:02:03.45".equals(Core.time(Core.parse("01:02:03.45"))),"time");
            require(Core.marker(true,7,6,21)==5.99,"crossing");
            require(Core.paste("file:///invalid").isEmpty(),"validation");
            Engine engine=new Engine(app,new Engine.Progress(){
                public void show(String msg){}
                public void diagnostic(String msg){
                    if(!live && !msg.isEmpty())diagnostic=msg.substring(0,Math.min(200,msg.length()));
                    if(live && msg.contains("ffmpeg exited"))diagnostic+=" ffmpeg code "+msg.replaceAll("[^0-9-]","");
                    if(live)for(String term:new String[]{"cannot allocate","Cannot load","could not find","unknown","missing",
                            "invalid","failed","connection","I/O error","refused","Unable","unsupported","error","no such","network","bad request",
                            "not found","resolve","segmentation","blocked","resource","No space","broken pipe","unrecognized",
                            "could not","404 Not Found","Input/output","end of file","first segment","TLS","encoder","header","option","unavailable","couldn't","cannot","is not set","403","HTTP Error","404","429","timeout",
                            "timed out","No address associated","certificate","SSL","failed to resolve",
                            "Invalid data","format is not available","Protocol not found","Unable to open",
                            "Connection refused","exit code","Unable to download","HTTP error","IO error",
                            "Invalid argument","Could not open","Unrecognized option","ffmpeg exited",
                            "Permission denied","Error opening","does not support","Failed to open","postprocessing",
                            "Could not write","Output file is empty","Encoder not found","network is unreachable"})
                        if(msg.toLowerCase().contains(term.toLowerCase()) && !diagnostic.contains(term))
                            diagnostic+=" "+term;
                }
            });
            Engine.Info media=engine.inspect(url);
            report.putString("source",media.duration+" seconds, "+media.heights.length+" choices");
            if(!live)require(Math.abs(media.duration-21)<0.15,"duration");
            if(live){
                String size=java.util.Arrays.asList(media.heights).contains("360p")?"360p":"Best available";
                File work=Files.createTempDirectory(app.getCacheDir().toPath(),"live").toFile();
                try {
                    File saved=engine.export(work,url,false,size,10,13,true);
                    android.media.MediaMetadataRetriever probe=new android.media.MediaMetadataRetriever();
                    try{
                        probe.setDataSource(saved.getAbsolutePath());
                        long ms=Long.parseLong(probe.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION));
                        require(Math.abs(ms-3000)<=200,"YouTube duration");
                        require("yes".equals(probe.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO)),"missing audio");
                        require("yes".equals(probe.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_HAS_VIDEO)),"missing video");
                        report.putString("youtube",ms+" ms, "+saved.length()+" bytes including audio");
                    }finally{probe.release();}
                } finally {Engine.clean(work);}
            } else {
                if(!"ui".equals(scenario)){
                    for(String name:new String[]{"full.mp4","clip.mp4","audio.mp3"}){
                        boolean audio=name.endsWith(".mp3"),full=name.startsWith("full");
                        Uri uri=engine.save(url,"Kitclip test",audio,audio?"192 kbps":"Best available",
                                full?0:2.4,full?0:17.4,true);
                        try(InputStream src=app.getContentResolver().openInputStream(uri)){
                            File file=new File(app.getFilesDir(),name);
                            Files.copy(src,file.toPath(),java.nio.file.StandardCopyOption.REPLACE_EXISTING);
                            report.putString(name,file.length()+" bytes");
                        } finally {app.getContentResolver().delete(uri,null,null);}
                    }
                }
                screen(url);
                report.putString("ui","shared URL and three themes");
            }
            finish(Activity.RESULT_OK,report);
        } catch(Throwable e) {
            report.putString("error",live && !(e instanceof Engine.Failure || e instanceof AssertionError)?e.getClass().getName():e.toString());
            report.putString("detail",diagnostic);
            finish(Activity.RESULT_CANCELED,report);
        }
    }
}
