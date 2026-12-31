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

    private static void touchTargets(View view) {
        if(view.getVisibility()!=View.VISIBLE)return;
        if(view instanceof android.widget.Button || view instanceof android.widget.EditText || view instanceof Timeline){
            int target=Math.round(48*view.getResources().getDisplayMetrics().density);
            require(view.getWidth()>=target && view.getHeight()>=target,
                    "Small touch target "+view.getClass().getSimpleName()+" "+view.getWidth()+"x"+view.getHeight());
        }
        if(view instanceof ViewGroup){
            ViewGroup group=(ViewGroup)view;
            for(int i=0;i<group.getChildCount();i++)touchTargets(group.getChildAt(i));
        }
    }
    private static void checkIcon(View root,String tag) {
        View button=root.findViewWithTag(tag);
        require(button.getContentDescription()!=null && ((TextView)button).getText().length()==0,
                "Missing accessible icon button "+tag);
        int w=button.getWidth(), h=button.getHeight();
        Bitmap icon=Bitmap.createBitmap(w,h,Bitmap.Config.ARGB_8888);
        button.draw(new Canvas(icon));
        int base=Color.green(icon.getPixel(w/2,h/4));
        int x0=w,y0=h,x1=0,y1=0;
        for(int y=h/4;y<3*h/4;y++) for(int x=w/4;x<3*w/4;x++){
            if(Math.abs(Color.green(icon.getPixel(x,y))-base)<65)continue;
            x0=Math.min(x0,x);x1=Math.max(x1,x+1);
            y0=Math.min(y0,y);y1=Math.max(y1,y+1);
        }
        icon.recycle();
        require(x1-x0>w/6 && y1-y0>h/6 && Math.abs(x1+x0-w)<6 && Math.abs(y1+y0-h)<6,
                "Missing or off-center "+tag);
    }
    private static void checkThemeSwitch(View view,String name){
        ThemeSwitch control=view.findViewWithTag("themeSwitch");
        int theme=name.equals("Dark")?0:name.equals("Light")?1:2;
        Controls palette=new Controls(view.getContext(),theme);
        int w=control.getWidth(),h=control.getHeight();
        require(w>=palette.dp(48) && h>=palette.dp(48),"Small theme switch");
        Bitmap bmp=Bitmap.createBitmap(w,h,Bitmap.Config.ARGB_8888);
        control.draw(new Canvas(bmp));
        for(int side:new int[]{-1,1}){
            int center=Math.round(w/2f+side*17*view.getResources().getDisplayMetrics().density);
            boolean selected=(side==1)==(theme==1);
            int surface=selected?palette.accent:palette.input;
            int ink=selected?palette.on:palette.sub;
            int pixels=0,contrast=0;
            for(int y=h/2-palette.dp(9);y<h/2+palette.dp(9);y++){
                for(int x=center-palette.dp(9);x<center+palette.dp(9);x++){
                    int value=Color.green(bmp.getPixel(x,y));
                    int delta=Math.abs(value-Color.green(surface));
                    contrast=Math.max(contrast,delta);
                    if(selected?Math.abs(value-Color.green(ink))<=12:delta>28)pixels++;
                }
            }
            require(pixels>6 && bmp.getPixel(center,h/2-palette.dp(11))==surface,
                    name+" switch icon or thumb contrast");
            if(!selected)require(contrast<Math.abs(Color.green(ink)-Color.green(surface)),
                    name+" hint should stay muted");
        }
        require(bmp.getPixel(w/2,h/2)==palette.input,"Icons must share one track");
        bmp.recycle();
    }
    private void checkMidSlide(View view){
        ThemeSwitch t=view.findViewWithTag("themeSwitch");
        boolean before=t.isChecked();
        int w=t.getWidth(), h=t.getHeight();
        Bitmap frame=Bitmap.createBitmap(w,h,Bitmap.Config.ARGB_8888);
        runOnMainSync(()->{
            long now=android.os.SystemClock.uptimeMillis();
            for(int a:new int[]{MotionEvent.ACTION_DOWN,MotionEvent.ACTION_MOVE,MotionEvent.ACTION_CANCEL}){
                float pos=a==MotionEvent.ACTION_DOWN?(before?.71f:.29f):.5f;
                MotionEvent e=MotionEvent.obtain(now,now+20,a,pos*w,h/2f,0);
                t.dispatchTouchEvent(e);e.recycle();
                if(a==MotionEvent.ACTION_MOVE)t.draw(new Canvas(frame));
            }
        });
        int center=Color.green(frame.getPixel(w/2,h/2));
        int surface=Color.green(frame.getPixel(w/2,h/2-h/5));
        require(Math.abs(center-surface)>100 && t.isChecked()==before,"Traveling icon or cancelled drag");
        frame.recycle();
    }
    private void chooseNight(Main activity,View view,String name) {
        runOnMainSync(()->view.findViewWithTag("settings").performClick());
        waitForIdleSync();
        View sheet=activity.dialog.getWindow().getDecorView();
        touchTargets(sheet);
        View choice=find(sheet,name);
        require(choice!=null,"Missing "+name);
        runOnMainSync(choice::performClick);
        waitForIdleSync();
    }
    private void switchTheme(View view,boolean right,boolean drag){
        runOnMainSync(()->{
            View switcher=view.findViewWithTag("themeSwitch");
            long when=android.os.SystemClock.uptimeMillis();
            int[] events=drag?new int[]{MotionEvent.ACTION_DOWN,MotionEvent.ACTION_MOVE,MotionEvent.ACTION_UP}:
                    new int[]{MotionEvent.ACTION_DOWN,MotionEvent.ACTION_UP};
            for(int a:events){
                // Tap the active thumb, or drag from the thumb to the opposite endpoint.
                boolean atRight=!drag || a==MotionEvent.ACTION_DOWN?!right:right;
                float pos=atRight?.71f:.29f;
                MotionEvent e=MotionEvent.obtain(when,when+40,a,switcher.getWidth()*pos,switcher.getHeight()/2f,0);
                switcher.dispatchTouchEvent(e);e.recycle();
            }
        });
        waitForIdleSync();
        ThemeSwitch current=view.findViewWithTag("themeSwitch");
        require(current.isChecked()==right,"Switch failed");
    }
    // Use the same illustrative media as the Windows README screenshots.
    // This code is compiled only into the instrumented emulator build.
    private void sample(Main app,View view) {
        try {
            java.lang.reflect.Field data=Main.class.getDeclaredField("info");
            data.setAccessible(true);
            data.set(app,new Engine.Info(new org.json.JSONObject()
                .put("title","A summer evening in the mountains").put("duration",210.89).put("filesize",40100000),
                new org.json.JSONArray("[1080,720,360]")));
            java.lang.reflect.Field editing=Main.class.getDeclaredField("updating");
            editing.setAccessible(true);
            editing.setBoolean(app,true);
            try{
                java.lang.reflect.Field link=Main.class.getDeclaredField("link");
                link.setAccessible(true);
                ((TextView)link.get(app)).setText("https://example.org/summer.mp4");
            }finally{editing.setBoolean(app,false);}
            Timeline t=view.findViewWithTag("timeline");
            t.reset(210.89);t.move(false,125);t.move(true,35);
            Bitmap still=BitmapFactory.decodeFile(new File(app.getFilesDir(),"demo.png").getPath());
            require(still!=null,"Missing README demo");
            t.preview.close();t.preview.poster=still;
            java.util.Arrays.fill(t.preview.tiles,still);
            java.lang.reflect.Method refresh=Main.class.getDeclaredMethod("refresh");
            refresh.setAccessible(true);refresh.invoke(app);
        }catch(Exception e){throw new AssertionError(e);}
    }
    private void checkPlayer(View view)throws Exception {
        Player player=view.findViewWithTag("player");
        Timeline t=view.findViewWithTag("timeline");
        runOnMainSync(player::performClick);
        boolean[] playing={false};
        for(int i=0;i<180&&!playing[0];i++){
            Thread.sleep(100);
            runOnMainSync(()->playing[0]=t.playhead>t.start+.10 && "Pause preview".contentEquals(player.getContentDescription()));
        }
        require(playing[0],"preview did not start at selected time");
        double[] paused={0};
        runOnMainSync(()->{player.performClick();paused[0]=t.playhead;});
        Thread.sleep(220);
        runOnMainSync(()->{
            require(t.playhead==paused[0]&&t.playhead>=t.start-.1,"pause position");
            player.performClick();
        });
        boolean[] resumed={false};
        for(int i=0;i<60&&!resumed[0];i++){
            Thread.sleep(100);
            runOnMainSync(()->resumed[0]=t.playhead>paused[0]+.1);
        }
        require(resumed[0],"preview did not resume");
        runOnMainSync(()->{player.stop();require(t.playhead<0&&player.media==null,"preview release");});
        report.putString("player","selected start, playhead, pause, resume, release");
    }
    private void checkSpacing(View view){
        int low=Integer.MAX_VALUE,high=0;
        int limit=Math.round(48*view.getResources().getDisplayMetrics().density);
        for(String title:new String[]{"Video\nMP4","Audio\nMP3","Transcript\nTXT"}){
            Controls.Format f=(Controls.Format)find(view,title);
            require(f!=null&&f.getWidth()>=limit&&f.getHeight()>=limit,"format size");
            int space=f.getWidth()-f.titleWidth();
            require(space>=0,"clipped format");
            low=Math.min(low,space);high=Math.max(high,space);
        }
        if(((android.widget.LinearLayout)find(view,"Video\nMP4").getParent()).getOrientation()==0)
            require(high-low<=1,"side padding");
    }
    private void testWaveRetry(View view)throws Exception{
        Timeline t=view.findViewWithTag("timeline");
        Preview p=t.preview;
        Engine.Info data=p.info;
        File original=data.local;
        File valid=data.preview;
        double from=t.start,to=t.end;
        int height=t.getHeight();
        View retry=view.findViewWithTag("waveRetry");
        require(valid!=null&&valid.isFile(),"missing synthetic preview");
        String json="{'duration':21,'formats':["+
            "{'vcodec':'none','acodec':'aac','protocol':'https','format_id':'other','filesize':45678},"+
            "{'vcodec':'none','acodec':'aac','protocol':'https','format_id':'small','filesize':12345},"+
            "{'vcodec':'none','acodec':'aac','protocol':'https','format_id':'excluded','filesize':60000000}]}";
        Engine.Info formats=new Engine.Info(new org.json.JSONObject(json),new org.json.JSONArray());
        require(Waveform.tracks(formats).equals(java.util.Arrays.asList("small","other")),"audio format priority");
        try{
            // Force a real decoder failure after the trim handles have moved.
            runOnMainSync(()->{
                data.local=new File(getTargetContext().getCacheDir(),"absent-wave-test.mp4");
                p.levels=null;p.reveal=0;p.waveFailed=true;
                p.retryAudio();
            });
            for(int i=0;i<2;i++){
                boolean fail=i==0;
                boolean[] done={false};
                for(int j=0;j<150&&!done[0];j++){
                    Thread.sleep(80);
                    runOnMainSync(()->done[0]=fail?p.waveFailed:p.levels!=null&&p.reveal>.99f);
                }
                require(done[0],fail?"unavailable state":"waveform retry");
                waitForIdleSync();
                runOnMainSync(()->{
                    require(t.start==from&&t.end==to&&t.getHeight()==height,"waveform moved trim");
                    require((retry.getVisibility()==View.VISIBLE)==fail,"retry visibility");
                    if(fail){
                        require(retry.getWidth()>=48*view.getResources().getDisplayMetrics().density,"retry tap size");
                        data.local=valid;
                        require(retry.performClick(),"retry click");
                        require(!p.waveFailed&&retry.getVisibility()!=View.VISIBLE,"retry pending state");
                    }
                });
            }
        }finally{runOnMainSync(()->data.local=original);}
        report.putString("waveform","format order, decode failure and retry preserved trim");
    }

    private void screen(String url) throws Exception {
        Intent intent=new Intent(getTargetContext(),Main.class).setAction(Intent.ACTION_SEND)
                .setType("text/plain").putExtra(Intent.EXTRA_TEXT,"A sample ("+url+").")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        require(url.equals(Main.shared(intent)),"share URL");
        Activity activity=startActivitySync(intent);
        View view=activity.getWindow().getDecorView();
        boolean[] ready={false};
        for(int i=0;i<450 && !ready[0];i++){
            Thread.sleep(200);
            runOnMainSync(()->ready[0]=find(view,"Download video")!=null);
        }
        require(ready[0],"shared link did not load");
        final boolean[] filled={false};
        for(int i=0;i<300&&!filled[0];i++){
            Thread.sleep(150);
            runOnMainSync(()->{
                Timeline timeline=view.findViewWithTag("timeline");
                if(timeline.preview==null)return;
                int count=0;for(Bitmap image:timeline.preview.tiles)if(image!=null)count++;
                boolean sound=false;
                if(timeline.preview.levels!=null){
                    float[] bars=Core.bars(timeline.preview.levels,200);
                    if(bars!=null)for(float v:bars)if(v>0.2f){sound=true;break;}
                }
                filled[0]=count==12&&sound&&timeline.preview.reveal>=.99f;
            });
        }
        require(filled[0],"timeline incomplete");
        report.putString("preview","12 frames and animated audio levels");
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
        if("full".equals(scenario))testWaveRetry(view);
        boolean sample="readme".equals(scenario);
        if(sample)runOnMainSync(()->sample((Main)activity,view));
        else checkPlayer(view);
        chooseNight((Main)activity,view,"Dark");
        for(String name:new String[]{"Dark","Light","Mocha"}){
            if(name.equals("Light"))switchTheme(view,true,false);
            if(name.equals("Mocha"))chooseNight((Main)activity,view,"Catppuccin Mocha");
            waitForIdleSync();
            touchTargets(view);
            boolean[] range={false};
            runOnMainSync(()->range[0]=find(view,sample?"01:30.00":"00:15.00")!=null && find(view,"Download clip")!=null);
            require(range[0],"dragged range lost in "+name);
            waitForIdleSync();
            Thread.sleep(300);
            Bitmap bmp=Bitmap.createBitmap(view.getWidth(),view.getHeight(),Bitmap.Config.ARGB_8888);
            runOnMainSync(()->{
                view.draw(new Canvas(bmp));
                checkSpacing(view);
                checkIcon(view,"settings");checkIcon(view,"paste");
            });
            checkThemeSwitch(view,name);
            checkMidSlide(view);
            require(find(view,"Best available").getPaddingLeft()>0,"Quality padding lost");
            try(OutputStream f=new FileOutputStream(new File(getTargetContext().getFilesDir(),name+".png"))){
                bmp.compress(Bitmap.CompressFormat.PNG,100,f);
            }
            bmp.recycle();
        }
        if(sample){runOnMainSync(activity::finish);return;}
        checkFormatControls(view);
        switchTheme(view,true,true);
        switchTheme(view,false,true);
        switchTheme(view,true,false);
        switchTheme(view,false,false);
        Thread.sleep(300);
        checkThemeSwitch(view,"Mocha");
        runOnMainSync(()->find(view,"Advanced options").performClick());
        waitForIdleSync();
        View sheet=((Main)activity).dialog.getWindow().getDecorView();
        touchTargets(sheet);
        runOnMainSync(()->find(sheet,"Precise").performClick());
        require(find(sheet,"Fast")!=null,"Switch cut mode");
        runOnMainSync(()->find(sheet,"Fast").performClick());
        require(find(sheet,"Precise")!=null,"Restore precise cut mode");
        runOnMainSync(()->find(sheet,"Done").performClick());
        waitForIdleSync();
        runOnMainSync(()->find(view,"Best available").performClick());
        waitForIdleSync();
        View menu=((Main)activity).dialog.getWindow().getDecorView();
        touchTargets(menu);
        runOnMainSync(()->find(menu,"Best available").performClick());
        waitForIdleSync();
        runOnMainSync(()->find(view,"Audio\nMP3").performClick());
        require(find(view,"192 kbps")!=null,"Audio quality");
        runOnMainSync(()->find(view,"Video\nMP4").performClick());
        require(find(view,"Best available")!=null,"Video quality");
        testUpdate((Main)activity,view);
        runOnMainSync(()->find(view,"Reset").performClick());
        require(find(view,"Duration")!=null&&find(view,"Download video")!=null,"range reset");
        runOnMainSync(activity::finish);
    }

    private void checkFormatControls(View root){
        runOnMainSync(()->{
            find(root,"Transcript\nTXT").performClick();
            require(find(root,"Save transcript")!=null,"transcript action");
            find(root,"Audio\nMP3").performClick();
            find(root,"Remove vocals").performClick();
            require(find(root,"Save instrumental")!=null,"music action");
            find(root,"Video\nMP4").performClick();
        });
        report.putString("controls","text and music");
    }
    private void features(Engine e,String url)throws Exception{
        Context app=getTargetContext();
        File dir=Files.createTempDirectory(app.getCacheDir().toPath(),"features-").toFile();
        Engine.Info remote=e.inspect(url);
        Uri sample=e.save(remote,new Engine.Job());
        try{
            Engine.Info local=e.importFile(sample,dir);
            require(local.duration>20.9&&local.audio&&local.video,"local file");
            for(String ext:new String[]{"flac","wav","mkv"}){
                Engine.Job j=new Engine.Job();j.container=ext;j.audio=!ext.equals("mkv");j.start=1;j.end=3;j.fast=!j.audio;
                require(e.render(local,dir,j).length()>1000,"local "+ext);
            }
            require(Main.links(url+" "+url+"?id=2 "+url).size()==2,"batch recognition");
            java.util.List<String> list=e.expand(url.replace("/fixture.mp4","/playlist"));
            require(list.size()==2,"playlist expansion");
            for(String item:list){
                Engine.Info m=e.inspect(item);require(m.bytes>0,"batch size");
                Uri output=e.save(m,new Engine.Job());
                app.getContentResolver().delete(output,null,null);
            }
            report.putString("parity","Local files, MKV, WAV, FLAC, link list, playlist x2");
        }finally{
            app.getContentResolver().delete(sample,null,null);Engine.clean(dir);
        }
    }
    private void audioTools(Engine e)throws Exception{
        File base=getTargetContext().getFilesDir();
        File dir=Files.createTempDirectory(e.app.getCacheDir().toPath(),"tools-").toFile();
        try{
            e.prepare();
            for(boolean speech:new boolean[]{true,false}){
                Engine.Job job=new Engine.Job();job.text=speech;job.instrumental=!speech;
                File result=AudioTools.create(e,new File(base,"speech.wav"),dir,job,0,5.3);
                if(speech){
                    String words=new String(Files.readAllBytes(result.toPath()),"UTF-8").toLowerCase(java.util.Locale.ROOT);
                    require(words.contains("fox")&&words.contains("forest"),"speech recognition");
                }else require(result.length()>20000,"instrumental audio");
                report.putString(speech?"Transcript":"Instrumental",result.length()+" bytes");
            }
        }finally{Engine.clean(dir);}
    }
    private void testUpdate(Main activity,View view) throws Exception {
        String json="[{'tag_name':'v2','draft':false,'prerelease':false,'assets':["+
                "{'state':'uploaded','name':'Kitclip-Android-arm64-v8a-3.apk'}]}]";
        org.json.JSONArray rows=new org.json.JSONArray(json);

        org.json.JSONObject file=rows.getJSONObject(0).getJSONArray("assets").getJSONObject(0);
        require(Updates.select(rows,"arm64-v8a",2).isEmpty(),"missing digest");
        file.put("size",3).put("digest","sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        require(Updates.find(rows,"arm64-v8a",2,"v3")==null,"changed release");
        Updates.Release asset=Updates.find(rows,"arm64-v8a",2,"v2");
        require(AppInstall.trusted(new java.net.URL("https://release-assets.githubusercontent.com/test"))
            && !AppInstall.trusted(new java.net.URL("https://github.com.invalid/test"))
            && !AppInstall.trusted(new java.net.URL("http://github.com/test")),"download hosts");
        AppInstall install=new AppInstall(activity,"v2",false);
        for(String payload:new String[]{"abc","ab","abd","abcd"}){
            ByteArrayOutputStream out=new ByteArrayOutputStream();
            boolean ok=false;
            try{
                install.receive(new ByteArrayInputStream(payload.getBytes("UTF-8")),out,asset);
                ok=true;
            }catch(IOException expected){}
            require(ok==payload.equals("abc"),"update integrity");
        }
        File currentApk=new File(activity.getApplicationInfo().sourceDir);
        boolean rejected=false;
        try{AppInstall.verify(activity,currentApk,Updates.version(activity));}catch(IOException expected){rejected=true;}
        require(rejected,"reject same version");
        android.content.pm.PackageInstaller installer=activity.getPackageManager().getPackageInstaller();
        int before=installer.getMySessions().size();
        try{
            install.prepare(currentApk);
            require(installer.getMySessions().size()==before+1,"Android install session");
        }finally{install.cancel();}
        boolean cancelled=false;
        try{install.receive(new ByteArrayInputStream("abc".getBytes("UTF-8")),new ByteArrayOutputStream(),asset);}
        catch(InterruptedIOException expected){cancelled=true;}
        require(cancelled,"cancel update");
        require(Updates.select(rows,"arm64-v8a",2).equals("v2"),"Android release");
        require(Updates.select(rows,"arm64-v8a",3).isEmpty(),"same release");
        require(Updates.select(rows,"x86_64",2).isEmpty(),"wrong ABI");
        rows.getJSONObject(0).put("prerelease",true);
        require(Updates.select(rows,"arm64-v8a",2).isEmpty(),"prerelease");
        SharedPreferences checks=activity.getSharedPreferences("release-schedule-test",Context.MODE_PRIVATE);
        checks.edit().clear().commit();
        require(Updates.enabled(checks)&&Updates.due(checks,1000),"default release checks");
        checks.edit().putLong(Updates.LAST,1000).commit();
        require(!Updates.due(checks,86400999)&&Updates.due(checks,86401000),"24 hour schedule");
        checks.edit().putBoolean(Updates.DAILY,false).commit();
        require(!Updates.due(checks,90000000),"disabled release checks");
        checks.edit().clear().commit();
        SharedPreferences p=Updates.pending(activity);
        long current=Updates.version(activity);
        for(long old:new long[]{current,current-1}){
            p.edit().putString("job","{}").putLong("version",old)
                .putLong("created",System.currentTimeMillis()).apply();
            require((Updates.take(activity)!=null)==(old<current),"upgrade required");
            require(Updates.take(activity)==null,"retry consumed once");
        }
        p.edit().putString("job","{}").putLong("version",current-1).putLong("created",1).apply();
        require(Updates.take(activity)==null,"expired retry");
        runOnMainSync(()->{
            activity.releaseCheck=()->"";
            activity.showFailure(new Engine.Failure("This site requires sign-in or verification. Try a public link."));
            require(find(view,"Update and Retry")==null,"login offered an update");
            activity.showFailure(new Engine.Failure(Engine.EXTRACTOR));
        });
        waitForIdleSync();
        touchTargets(view);
        runOnMainSync(()->find(view,"Update and Retry").performClick());
        Uri[] output={null};
        for(int i=0;i<270 && output[0]==null;i++){
            Thread.sleep(200);
            runOnMainSync(()->output[0]=activity.saved);
        }
        require(output[0]!=null,"button failed to retry");
        android.media.MediaMetadataRetriever probe=new android.media.MediaMetadataRetriever();
        try{
            probe.setDataSource(activity,output[0]);
            long ms=Long.parseLong(probe.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION));
            require(Math.abs(ms-15000)<200,"retried clip lost range");
            report.putString("Update and Retry",ms+" ms, release filtering and one-time resume passed");
        }finally{
            probe.release();
            activity.getContentResolver().delete(output[0],null,null);
        }
    }

    // Test the real OS callback, stopping before any permission or installation.
    private void installerTest(Context app)throws Exception{
        Main activity=(Main)startActivitySync(new Intent(app,Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        File apk=new File(activity.getFilesDir(),"installer-fixture.apk");
        AppInstall task=new AppInstall(activity,"vtest",false);
        long version=Updates.version(activity);
        java.util.concurrent.CountDownLatch approval=new java.util.concurrent.CountDownLatch(1);
        ActivityMonitor monitor=new ActivityMonitor(){
            @Override public ActivityResult onStartActivity(Intent intent){
                if(intent.hasExtra(android.content.pm.PackageInstaller.EXTRA_SESSION_ID))approval.countDown();
                return new ActivityResult(Activity.RESULT_CANCELED,null);
            }
        };
        addMonitor(monitor);
        try{
            AppInstall.verify(activity,apk,version+1);
            task.prepare(apk);
            runOnMainSync(()->{
                try{task.commit();}catch(Exception error){throw new AssertionError(error);}
            });
            require(approval.await(20,java.util.concurrent.TimeUnit.SECONDS),"Missing system approval");
            require(Updates.version(activity)==version,"Unexpected installation");
            report.putString("installer","Verified test signer, staged update and received Android confirmation request");
        }finally{
            removeMonitor(monitor);task.cancel();apk.delete();
            runOnMainSync(activity::finish);
        }
    }

    @Override public void onStart(){
        Context app=getTargetContext();
        boolean live="youtube".equals(scenario);
        String url=live?"https://www.youtube.com/watch?v=GHenFGnixzU":"http://127.0.0.1:8769/fixture.mp4";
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
                            "sign in","not a bot","cookies","age-restricted","authentication","private video",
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
            if("installer".equals(scenario)){installerTest(app);finish(Activity.RESULT_OK,report);return;}
            if("features".equals(scenario)){features(engine,url);finish(Activity.RESULT_OK,report);return;}
            if("tools".equals(scenario)){audioTools(engine);finish(Activity.RESULT_OK,report);return;}
            if("ui".equals(scenario) || "readme".equals(scenario)){
                screen(url);
                report.putString("ui","shared URL, touch targets, drag, themes, options and reset");
                finish(Activity.RESULT_OK,report);
                return;
            }
            if(live)engine.prime();
            Engine.Info media=engine.inspect(url);
            report.putString("source",media.duration+" seconds, "+media.heights.length+" choices");
            if(!live)require(Math.abs(media.duration-21)<0.15,"duration");
            if(live){
                String size=java.util.Arrays.asList(media.heights).contains("360p")?"360p":"Best available";
                File work=Files.createTempDirectory(app.getCacheDir().toPath(),"live").toFile();
                try {
                    Engine.Job j=new Engine.Job();j.start=10;j.end=13;j.quality=size;
                    File saved=engine.render(media,work,j);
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
                {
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
