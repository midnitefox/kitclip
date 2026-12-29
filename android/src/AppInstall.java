package io.github.midnitefox.kitclip;

import android.app.PendingIntent;
import android.content.*;
import android.content.pm.*;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import java.io.*;
import java.lang.ref.WeakReference;
import java.net.*;
import java.security.MessageDigest;
import java.util.Arrays;

// A tap authorizes one specific release. Only Android's package installer
// may replace the app. No code is loaded from the downloaded APK.
public final class AppInstall {
    static final long LIMIT=160L*1024*1024;
    private static final String BASE="https://github.com/midnitefox/kitclip/releases/download/";
    private static WeakReference<AppInstall> active=new WeakReference<>(null);
    private final Handler ui=new Handler(Looper.getMainLooper());
    private final Main app;
    private final PackageInstaller installer;
    final String tag;
    final boolean retry;
    volatile boolean cancelled;
    private volatile HttpURLConnection connection;
    private volatile int session=-1;
    private Intent approval;
    boolean committed;

    AppInstall(Main app,String tag,boolean retry){
        this.app=app;this.tag=tag;this.retry=retry;
        installer=app.getPackageManager().getPackageInstaller();
    }

    static boolean trusted(URL url){
        String h=url.getHost();
        return "https".equals(url.getProtocol()) && url.getUserInfo()==null
            && (url.getPort()==-1 || url.getPort()==443)
            && ("github.com".equals(h)||"release-assets.githubusercontent.com".equals(h)
                ||"objects.githubusercontent.com".equals(h));
    }
    private void check()throws IOException{
        if(cancelled||Thread.currentThread().isInterrupted())throw new InterruptedIOException();
    }
    private void progress(String label,int percent){
        ui.post(()->{if(!cancelled)app.installProgress(this,label,percent);});
    }
    private void download(Updates.Release asset,File out)throws Exception{
        if(!asset.valid())
            throw new IOException("Missing package digest");
        if(out.getParentFile().getUsableSpace()<2*asset.bytes)throw new IOException("Storage");
        URL url=new URL(BASE+asset.tag+"/"+asset.name);
        for(int redirect=0;redirect<=4;redirect++){
            check();
            if(!trusted(url))throw new IOException();
            HttpURLConnection c=(HttpURLConnection)url.openConnection();
            connection=c;
            c.setConnectTimeout(10000);c.setReadTimeout(18000);c.setUseCaches(false);
            c.setInstanceFollowRedirects(false);c.setRequestProperty("Accept-Encoding","identity");
            c.setRequestProperty("User-Agent","Kitclip-Android");
            try{
                int status=c.getResponseCode();
                if(status==301||status==302||status==303||status==307||status==308){
                    String location=c.getHeaderField("Location");
                    if(location==null)throw new IOException();
                    url=new URL(url,location);continue;
                }
                if(status!=200)throw new IOException();
                try(InputStream in=c.getInputStream();FileOutputStream dest=new FileOutputStream(out)){
                    receive(in,dest,asset);
                }
                return;
            }finally{connection=null;c.disconnect();}
        }
        throw new IOException("Too many redirects");
    }
    void receive(InputStream in,OutputStream dest,Updates.Release asset)throws Exception{
        MessageDigest digest=MessageDigest.getInstance("SHA-256");
        byte[] buffer=new byte[65536];
        long count=0;int previous=-1;
        for(int n;(n=in.read(buffer))!=-1;){
            check();
            count+=n;if(count>asset.bytes||count>LIMIT)throw new IOException();
            dest.write(buffer,0,n);digest.update(buffer,0,n);
            int percent=(int)(100*count/asset.bytes);
            if(previous!=percent){progress("Downloading Kitclip",percent);previous=percent;}
        }
        StringBuilder hash=new StringBuilder("sha256:");
        for(byte b:digest.digest())hash.append(String.format(java.util.Locale.ROOT,"%02x",b&255));
        if(count!=asset.bytes||!asset.digest.equalsIgnoreCase(hash.toString()))throw new IOException("Checksum");
    }

    static void verify(Context app,File apk,long version)throws Exception{
        PackageManager pm=app.getPackageManager();
        int flags=PackageManager.GET_SIGNING_CERTIFICATES;
        PackageInfo current=pm.getPackageInfo(app.getPackageName(),flags);
        PackageInfo next=pm.getPackageArchiveInfo(apk.getPath(),flags);
        if(next==null||next.signingInfo==null||current.signingInfo==null
                ||!app.getPackageName().equals(next.packageName)
                ||next.getLongVersionCode()!=version||version<=current.getLongVersionCode()
                ||(next.applicationInfo.flags&android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE)!=0
                ||!Arrays.equals(current.signingInfo.getApkContentsSigners(),next.signingInfo.getApkContentsSigners()))
            throw new IOException("Wrong app, version or signing identity");
    }

    void run(){
        File file=null;
        String error="Could not download the Kitclip update. Try again.";
        try{
            Updates.Release release=Updates.resolve(app,tag);
            check();
            file=File.createTempFile("kitclip-update-",".apk",app.getCacheDir());
            download(release,file);check();
            error="Update verification failed. Your app is unchanged.";
            progress("Verifying update",-1);
            verify(app,file,release.code);check();
            error="Could not prepare the update. Check your available storage.";
            prepare(file);
            ui.post(()->{if(!cancelled)app.installPrepared(this);});
        }catch(Exception ex){
            String message=error;
            abandon();
            ui.post(()->{if(!cancelled)app.installFailed(this,message);});
        }finally{if(file!=null)file.delete();}
    }

    void prepare(File file)throws Exception{
        PackageInstaller.SessionParams options=new PackageInstaller.SessionParams(
            PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        options.setAppPackageName(app.getPackageName());
        options.setSize(file.length());
        if(Build.VERSION.SDK_INT>=31)options.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
        session=installer.createSession(options);
        check();
        try(PackageInstaller.Session s=installer.openSession(session);
            InputStream in=new FileInputStream(file);OutputStream out=s.openWrite("base.apk",0,file.length())){
            byte[] block=new byte[65536];
            for(int n;(n=in.read(block))!=-1;){check();out.write(block,0,n);}
            s.fsync(out);
        }
        check();
    }
    void commit()throws Exception{
        check();
        Intent result=new Intent(app,Result.class).setAction(app.getPackageName()+".INSTALL_"+session);
        int flags=PendingIntent.FLAG_UPDATE_CURRENT;
        if(Build.VERSION.SDK_INT>=31)flags|=PendingIntent.FLAG_MUTABLE;
        PendingIntent callback=PendingIntent.getBroadcast(app,session,result,flags);
        active=new WeakReference<>(this);
        try(PackageInstaller.Session s=installer.openSession(session)){
            s.commit(callback.getIntentSender());committed=true;
        }
    }
    void showApproval(){
        if(approval==null||!app.hasWindowFocus()||cancelled)return;
        Intent screen=approval;approval=null;
        try{app.startActivity(screen);}
        catch(RuntimeException ex){app.installFailed(this,"Could not open Android’s installer.");}
    }
    private void abandon(){
        int id=session;session=-1;
        if(id>=0)try{installer.abandonSession(id);}catch(RuntimeException ignored){}
    }
    void cancel(){
        cancelled=true;
        HttpURLConnection c=connection;
        if(c!=null)new Thread(c::disconnect,"kitclip-cancel").start();
        abandon();
    }
    // Explicit, non-exported target for the system's installation status.
    public static final class Result extends BroadcastReceiver {
        @Override public void onReceive(Context context,Intent result){
            AppInstall task=active.get();
            if(task==null||task.cancelled||task.session<0||
               result.getIntExtra(PackageInstaller.EXTRA_SESSION_ID,-1)!=task.session||
               !(context.getPackageName()+".INSTALL_"+task.session).equals(result.getAction()))return;
            int status=result.getIntExtra(PackageInstaller.EXTRA_STATUS,PackageInstaller.STATUS_FAILURE);
            if(status==PackageInstaller.STATUS_PENDING_USER_ACTION){
                task.approval=result.getParcelableExtra(Intent.EXTRA_INTENT);
                if(task.approval==null)task.app.installFailed(task,"Android did not return an installer.");
                else task.showApproval();
            }else if(status!=PackageInstaller.STATUS_SUCCESS){
                task.app.installFailed(task,status==PackageInstaller.STATUS_FAILURE_ABORTED?
                    "Update cancelled.":"Android could not install the update. Your current version is still installed.");
            }
        }
    }
}
