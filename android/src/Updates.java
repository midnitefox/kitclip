package io.github.midnitefox.kitclip;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.regex.*;
import org.json.*;

// Fetch release metadata independently of user-initiated installation.
final class Updates {
    private static final String FEED="https://api.github.com/repos/midnitefox/kitclip/releases?per_page=20";
    private static final long WINDOW=30*60*1000L;

    static final String DAILY="dailyAppChecks";
    static final String LAST="lastAppCheck";
    static boolean enabled(SharedPreferences p){return p.getBoolean(DAILY,true);}
    static boolean due(SharedPreferences p,long now){
        long last=p.getLong(LAST,0);
        return enabled(p)&&(last<=0||last>now||now-last>=86400000L);
    }

    static long version(Context context) {
        try {
            return context.getPackageManager().getPackageInfo(context.getPackageName(),0).getLongVersionCode();
        } catch(android.content.pm.PackageManager.NameNotFoundException e) {
            throw new IllegalStateException(e);
        }
    }

    static String engine(Context context) {
        try (BufferedReader r=new BufferedReader(new InputStreamReader(
                context.getAssets().open("engine-version"),StandardCharsets.UTF_8))) {
            return "yt-dlp "+r.readLine();
        } catch(IOException e) { return "yt-dlp"; }
    }

    private static JSONArray feed() throws Exception {
        HttpURLConnection c=(HttpURLConnection)new URL(FEED).openConnection();
        c.setInstanceFollowRedirects(false);
        c.setConnectTimeout(8000);
        c.setReadTimeout(10000);
        c.setRequestProperty("User-Agent","Kitclip-Android");
        try {
            if(c.getResponseCode()!=200)throw new IOException();
            try(InputStream in=c.getInputStream();ByteArrayOutputStream out=new ByteArrayOutputStream()){
                byte[] block=new byte[8192];
                for(int n;(n=in.read(block))!=-1;){
                    if(out.size()+n>1024*1024)throw new IOException();
                    out.write(block,0,n);
                }
                return new JSONArray(out.toString("UTF-8"));
            }
        } finally { c.disconnect(); }
    }

    static final class Release {
        final String tag,name,digest;
        final long code,bytes;
        Release(String tag,long code,JSONObject file){
            this.tag=tag;this.code=code;this.name=file.optString("name");
            this.digest=file.optString("digest");this.bytes=file.optLong("size",-1);
        }
        boolean valid(){
            return bytes>0&&bytes<=AppInstall.LIMIT&&digest.matches("sha256:[a-fA-F0-9]{64}");
        }
    }
    static String check(long installed) throws Exception {
        return select(feed(),Build.SUPPORTED_ABIS[0],installed);
    }
    static Release resolve(Context app,String expected) throws Exception {
        Release found=find(feed(),Build.SUPPORTED_ABIS[0],version(app),expected);
        if(found==null)throw new IOException("Release no longer available");
        return found;
    }

    static String select(JSONArray releases,String abi,long installed) throws JSONException {
        Release update=find(releases,abi,installed,null);
        return update==null?"":update.tag;
    }

    static Release find(JSONArray releases,String abi,long installed,String expected) throws JSONException {
        Pattern name=Pattern.compile("Kitclip-Android-"+Pattern.quote(abi)+"-([1-9][0-9]{0,9})[.]apk");
        Release best=null;
        for(int i=0;i<releases.length();i++){
            JSONObject row=releases.getJSONObject(i);
            if(row.optBoolean("draft",true)||row.optBoolean("prerelease",true))continue;
            String tag=row.optString("tag_name");
            if(!tag.matches("[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}") || expected!=null&&!tag.equals(expected))continue;
            JSONArray files=row.getJSONArray("assets");
            for(int j=0;j<files.length();j++){
                JSONObject file=files.getJSONObject(j);
                Matcher m=name.matcher(file.optString("name"));
                if(!"uploaded".equals(file.optString("state"))||!m.matches())continue;
                long code=Long.parseLong(m.group(1));
                Release candidate=new Release(tag,code,file);
                if(code>installed&&candidate.valid()){installed=code;best=candidate;}
            }
        }
        return best;
    }

    // Persist only for an explicit update-and-retry handoff. Consume once on
    // reopening, and only retry if Android actually replaced the app.
    static SharedPreferences pending(Context c){
        return c.getSharedPreferences("pending-update",Context.MODE_PRIVATE);
    }
    static JSONObject take(Context c){
        SharedPreferences p=pending(c);
        String json=p.getString("job",null);
        if(json==null)return null;
        long elapsed=System.currentTimeMillis()-p.getLong("created",0);
        long old=p.getLong("version",Long.MAX_VALUE);
        p.edit().clear().apply();
        if(elapsed<0 || elapsed>WINDOW || version(c)<=old)return null;
        try {return new JSONObject(json);}catch(JSONException e){return null;}
    }
}
