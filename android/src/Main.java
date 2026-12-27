package io.github.midnitefox.kitclip;

import android.app.*;
import android.content.*;
import android.graphics.Typeface;
import android.graphics.drawable.InsetDrawable;
import io.github.midnitefox.kitclip.Glyph.Mark;

import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.*;
import java.util.concurrent.*;
import java.io.*;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import org.json.*;

public final class Main extends Activity {
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final Runnable inspectLater=()->inspect();
    private int theme,night;
    private Controls ui;
    private String url="", next="", fileName="";
    private Engine.Info info;
    private Engine engine,idle;
    private boolean saving, audio, fast, updating;
    private boolean offer, checking;
    private int checkId;
    private JSONObject resume;
    Callable<String> releaseCheck=()->Updates.check(Updates.version(this));
    private int qualityIndex;
    Uri saved;
    private EditText link, from, to;
    private TextView headline, length, status, selected;
    private Button quality, advanced,folderButton;
    private Uri outputFolder;
    private String destination="Downloads/Kitclip";
    private Controls.Action paste,action,reset;
    private Controls.Format video,sound,transcript;
    private Controls.Action openFile,h3;
    private Button vocals,replay;
    private TextView estimate,qualityLabel,hint,queueText;
    private ProgressBar progress;
    private Player player;
    private Preview preview;
    private final ExecutorService previews=Executors.newSingleThreadExecutor();
    private final ArrayList<Entry> batch=new ArrayList<>();
    private LinearLayout normal,profile,queue;
    private final Button[] rotations=new Button[4],locks=new Button[4];
    private File session;
    private int rotate,rate,retries=2;
    private boolean asText,instrumental,metadata,oldAudio,oldText,oldMusic;
    private double oldStart,oldEnd;
    private int oldIndex;
    private String videoExt="mp4",audioExt="mp3";
    private long began;
    private final Runnable timer=new Runnable(){
        public void run(){if(engine!=null){drawStatus();handler.postDelayed(this,500);}}
    };
    private String currentStatus="";
    private static final class Entry{
        final String link;
        Engine.Info media;
        Uri saved;
        String error;
        Entry(String link){this.link=link;}
    }
    private Timeline trim;
    private ThemeSwitch switcher;
    private ScrollView scroll;
    private LinearLayout editor, result;
    Dialog dialog;
    private final String[] rates={"192 kbps","128 kbps","320 kbps"};

    private int dp(int x){return Math.round(getResources().getDisplayMetrics().density*x);}
    private LinearLayout stack(boolean vertical){
        LinearLayout l=new LinearLayout(this);
        l.setOrientation(vertical?LinearLayout.VERTICAL:LinearLayout.HORIZONTAL);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }
    private <V extends View> V add(LinearLayout parent,V view,int height,int space){
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(-1,height<0?-2:dp(height));
        params.topMargin=dp(space);
        parent.addView(view,params);
        return view;
    }
    private void flex(LinearLayout parent,View view,int height,int gap){
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(0,height<0?-2:dp(height),1);
        p.leftMargin=dp(gap);
        parent.addView(view,p);
    }
    private LinearLayout panel(LinearLayout parent){
        LinearLayout panel=add(parent,stack(true),-1,10);
        panel.setBackground(ui.shape(ui.card,ui.line,15));
        panel.setPadding(dp(13),dp(7),dp(13),dp(8));
        return panel;
    }
    private TextView text(String value,int size,int color,boolean bold){
        TextView t=new TextView(this);
        t.setText(value);t.setTextSize(size);t.setTextColor(color);t.setGravity(Gravity.CENTER_VERTICAL);
        if(bold)t.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        return t;
    }
    private EditText input(String hint){
        EditText e=new EditText(this);
        e.setSingleLine(true);e.setTextSize(14);e.setTextColor(ui.fg);e.setHintTextColor(ui.sub);
        e.setBackground(new InsetDrawable(ui.shape(ui.input,ui.rim,9),0,dp(6),0,dp(6)));
        e.setPadding(dp(10),0,dp(10),0);
        e.setHint(hint);e.setImeOptions(EditorInfo.IME_ACTION_DONE);return e;
    }
    private void unfocus(){
        View focus=getCurrentFocus();
        if(focus!=null){
            getSystemService(InputMethodManager.class).hideSoftInputFromWindow(focus.getWindowToken(),0);
            focus.clearFocus();
        }
    }
    private EditText stamp(boolean first){
        String name=first?"Start":"End";
        EditText t=input(name);
        t.setContentDescription(name+" time");t.setGravity(Gravity.CENTER);
        t.setSelectAllOnFocus(true);
        t.setInputType(InputType.TYPE_CLASS_DATETIME|InputType.TYPE_DATETIME_VARIATION_TIME);
        t.setKeyListener(android.text.method.DigitsKeyListener.getInstance("0123456789:.,"));
        t.setOnEditorActionListener((v,id,e)->{unfocus();return true;});
        t.setOnFocusChangeListener((v,focus)->{
            if(!focus && trim!=null && !updating && !t.getText().toString().equals(stampValue(first?trim.start:trim.end))){
                double value=Core.parse(t.getText().toString());
                if(value<0){status.setText("Enter seconds or minutes and seconds.");rangeChanged();}
                else trim.move(first,value);
            }
        });
        return t;
    }

    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        String tree=getPreferences(0).getString("tree","");
        if(!tree.isEmpty()){outputFolder=Uri.parse(tree);destination=getPreferences(0).getString("dest","Selected folder");}
        theme=getPreferences(0).getInt("theme",0);
        night=getPreferences(0).getInt("night",theme==2?2:0);
        render();
        String shared=shared(getIntent());
        JSONObject job=Updates.take(this);
        Uri file=sharedFile(getIntent());
        if(file!=null)openLocal(file);
        else if(!shared.isEmpty()) accept(shared);
        else if(job!=null && Intent.ACTION_MAIN.equals(getIntent().getAction())){
            resume=job;
            accept(job.optString("url"));
        }else prime();
    }
    static String shared(Intent i){
        if(!Intent.ACTION_SEND.equals(i.getAction()) || !"text/plain".equals(i.getType())) return "";
        CharSequence text=i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        return text==null?"":String.join(" ",links(text.toString()));
    }
    @Override protected void onNewIntent(Intent incoming){
        super.onNewIntent(incoming);
        if(dialog!=null)dialog.dismiss();
        Uri file=sharedFile(incoming);
        if(file!=null){
            if(saving)Toast.makeText(this,"Finish the current export first.",Toast.LENGTH_SHORT).show();
            else if(info!=null&&trim.clipped())new AlertDialog.Builder(this).setMessage("Replace this clip selection?")
                    .setNegativeButton("Keep",null).setPositiveButton("Replace",(d,w)->openLocal(file)).show();
            else openLocal(file);
            return;
        }
        String incomingUrl=shared(incoming);
        if(incomingUrl.isEmpty()) return;
        if(saving){
            next=incomingUrl;
            Toast.makeText(this,"Link ready after this download",Toast.LENGTH_SHORT).show();
        }else if(info!=null && trim.clipped()){
            new AlertDialog.Builder(this).setMessage("Replace this clip selection?")
                    .setNegativeButton("Keep",null).setPositiveButton("Replace",(d,w)->accept(incomingUrl)).show();
        }else accept(incomingUrl);
    }

    private void render(){
        double a=trim==null?0:trim.start, b=trim==null?0:trim.end;
        boolean wasH3=trim!=null&&trim.h3;int lock=trim==null?0:trim.locked;
        if(player!=null)player.stop();
        String existing=link==null?url:link.getText().toString();
        String message=status==null?"":status.getText().toString();
        float previous=switcher==null?(theme==1?1:0):switcher.position();
        int oldY=scroll==null?0:scroll.getScrollY();
        ui=new Controls(this,theme);
        getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(ui.bg));
        LinearLayout root=stack(true);
        root.setBackgroundColor(ui.bg);root.setFocusableInTouchMode(true);
        root.setOnApplyWindowInsetsListener((v,in)->{
            v.setPadding(in.getSystemWindowInsetLeft()+dp(14),in.getSystemWindowInsetTop()+dp(4),
                         in.getSystemWindowInsetRight()+dp(14),in.getSystemWindowInsetBottom()+dp(6));
            return in;
        });
        LinearLayout header=add(root,stack(false),48,0);
        ImageView fox=new ImageView(this);
        fox.setImageResource(theme==0?R.drawable.fox:theme==1?R.drawable.fox_light:R.drawable.fox_mocha);
        header.addView(fox,dp(30),dp(30));
        flex(header,text("Kitclip",21,ui.fg,true),48,9);
        switcher=new ThemeSwitch(this,theme==1,ui);
        switcher.setTag("themeSwitch");
        switcher.setOnCheckedChangeListener((v,light)->changeTheme(light?1:night));
        header.addView(switcher,dp(80),dp(48));
        Controls.Action settings=ui.new Action(null,Mark.GEAR,false,this::settings);
        settings.setTag("settings");
        settings.setContentDescription("Settings");
        settings.setTooltipText("Settings");
        header.addView(settings,dp(48),dp(48));
        scroll=new ScrollView(this);
        scroll.setVerticalScrollBarEnabled(false);
        root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        LinearLayout body=stack(true);
        scroll.addView(body,new ScrollView.LayoutParams(-1,-2));
        LinearLayout source=panel(body);
        LinearLayout row=add(source,stack(false),48,0);
        link=input("Video or audio link");
        ui.decorate(link,Mark.LINK,null,ui.sub);
        link.setContentDescription("Video or audio link");
        link.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI);
        link.setImeOptions(EditorInfo.IME_ACTION_GO);
        link.setText(existing);
        link.setTextSize(14);
        link.setEllipsize(TextUtils.TruncateAt.END);
        link.setOnEditorActionListener((v,id,e)->{inspect();return true;});
        link.addTextChangedListener(new TextWatcher(){
            public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            public void onTextChanged(CharSequence s,int start,int before,int count){}
            public void afterTextChanged(Editable s){
                if(updating)return;
                handler.removeCallbacks(inspectLater);
                if(!saving){
                    stop();clearSource();next="";saved=null;status.setText("");refresh();
                    if(s.length()>0)handler.postDelayed(inspectLater,650);
                }
            }
        });
        flex(row,link,48,0);
        paste=ui.new Action(null,Mark.PASTE,true,()->{
            ClipData data=getSystemService(android.content.ClipboardManager.class).getPrimaryClip();
            CharSequence value=data!=null && data.getItemCount()>0?data.getItemAt(0).getText():null;
            accept(value==null?"":value.toString());
        });
        paste.setTag("paste");
        paste.setContentDescription("Paste link");
        paste.setTooltipText("Paste link");
        LinearLayout.LayoutParams pp=new LinearLayout.LayoutParams(dp(48),dp(48));
        pp.leftMargin=dp(2);pp.rightMargin=-dp(6);row.addView(paste,pp);
        openFile=ui.new Action(null,Mark.FOLDER,false,this::pick);
        openFile.setContentDescription("Open local video or audio");openFile.setTooltipText("Open file");
        row.addView(openFile,dp(48),dp(48));
        player=add(source,new Player(this),144,5);
        LinearLayout metadata=add(source,stack(false),-1,3);
        metadata.setPadding(dp(1),0,dp(1),dp(4));
        headline=text("",15,ui.fg,true);
        flex(metadata,headline,-1,0);
        headline.setMaxLines(2);headline.setEllipsize(TextUtils.TruncateAt.END);
        length=text("",13,ui.sub,false);
        length.setPadding(dp(10),0,0,0);
        metadata.addView(length,-2,-2);

        queue=panel(body);
        queueText=add(queue,text("",14,ui.fg,false),-1,6);
        editor=panel(body);
        LinearLayout cap=add(editor,stack(false),48,0);
        TextView clipTitle=text("Clip range",16,ui.fg,true);
        ui.decorate(clipTitle,Mark.CUT,null,ui.fg);
        cap.addView(clipTitle,-2,-2);
        selected=text("",12,ui.sub,false);
        selected.setGravity(Gravity.CENTER);
        boolean narrow=getResources().getConfiguration().screenWidthDp<354 ||
                getResources().getConfiguration().fontScale>1.1f;
        if(narrow)flex(cap,new View(this),1,0);else flex(cap,selected,-1,0);
        reset=ui.new Action("Reset",Mark.RESET,false,()->{unfocus();trim.reset(info.duration);refresh();});
        cap.addView(reset,-2,dp(48));
        trim=add(editor,new Timeline(this,ui.accent,ui.card,ui.line,this::rangeChanged),76,0);
        trim.h3=wasH3;trim.locked=lock;trim.rotation=rotate;
        trim.seek=()->{
            if(preview!=null){player.stop();preview.seek(trim.left?trim.start:trim.end,!trim.left);}
        };
        player.timeline=trim;
        trim.setTag("timeline");
        LinearLayout times=add(editor,stack(false),-1,0);
        from=stamp(true);to=stamp(false);
        timeField(times,"Start",from,0,narrow);
        timeField(times,"End",to,14,narrow);
        if(narrow)add(editor,selected,-1,2);
        replay=add(editor,ui.row("Most replayed",Mark.CUT,Mark.NEXT,()->trim.jump(info.peak)),48,2);

        LinearLayout options=panel(body);
        LinearLayout titleRow=add(options,stack(false),48,0);
        flex(titleRow,text("Download options",16,ui.fg,true),48,0);
        h3=ui.new Action("H3",null,false,this::toggleH3);titleRow.addView(h3,dp(66),dp(48));
        normal=add(options,stack(true),-1,0);
        LinearLayout formats=add(normal,stack(false),-1,3);
        video=ui.new Format("Video","MP4",()->mode(false));
        sound=ui.new Format("Audio","MP3",()->mode(true));
        transcript=ui.new Format("Transcript","TXT",this::textMode);
        flex(formats,video,-1,0);flex(formats,sound,-1,6);flex(formats,transcript,-1,6);
        qualityLabel=add(normal,text("Quality",14,ui.fg,true),-1,9);
        quality=add(normal,ui.row("",null,Mark.DOWN,this::chooseQuality),48,0);
        vocals=add(normal,ui.row("Remove vocals",null,null,()->{
            instrumental=!instrumental;audioExt="mp3";qualityIndex=0;refresh();
        }),48,0);
        hint=add(normal,text("",13,ui.sub,false),-1,5);
        advanced=add(normal,ui.row("Advanced options",Mark.SLIDERS,Mark.NEXT,this::advancedOptions),48,0);
        profile=add(options,stack(true),-1,0);
        add(profile,text("Rotate",14,ui.fg,true),-1,4);
        LinearLayout rr=add(profile,stack(false),48,2);
        add(profile,text("Length",14,ui.fg,true),-1,6);
        LinearLayout ll=add(profile,stack(false),48,2);
        for(int i=0;i<4;i++){
            final int index=i;
            rotations[i]=ui.new Action((90*i)+"°",null,false,()->{
                rotate=index*90;trim.rotation=rotate;player.stop();trim.invalidate();refresh();
            });
            locks[i]=ui.new Action((5+i)+"s",null,false,()->{
                trim.locked=trim.locked==index+5?0:index+5;
                if(trim.locked!=0)trim.move(true,trim.start);
                trim.invalidate();refresh();
            });
            flex(rr,rotations[i],48,i==0?0:6);flex(ll,locks[i],48,i==0?0:6);
        }
        add(profile,text("H.264  ·  24 fps  ·  Up to 720p",13,ui.sub,false),-1,4);
        estimate=add(options,text("",13,ui.sub,false),-1,4);
        LinearLayout footer=add(options,stack(false),-1,6);
        options.setPadding(0,dp(7),0,0);
        for(int i=0;i<options.getChildCount()-1;i++){
            LinearLayout.LayoutParams p=(LinearLayout.LayoutParams)options.getChildAt(i).getLayoutParams();
            p.leftMargin=p.rightMargin=dp(13);
        }
        GradientDrawable footerBg=ui.shape(ui.foot,ui.line,0);
        int r=dp(15);
        footerBg.setCornerRadii(new float[]{0,0,0,0,r,r,r,r});
        footer.setBackground(footerBg);
        footer.setPadding(dp(13),dp(5),dp(13),dp(6));
        footer.addView(text("Save to",14,ui.fg,true),-2,-2);
        folderButton=ui.row(destination,Mark.FOLDER,Mark.NEXT,this::destinationSheet);
        folderButton.setTextSize(13);folderButton.setSingleLine(true);folderButton.setEllipsize(TextUtils.TruncateAt.MIDDLE);
        flex(footer,folderButton,48,12);
        View separator=add(root,new View(this),1,6);
        separator.setBackgroundColor(ui.line);
        progress=add(root,new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal),5,1);
        progress.setProgressTintList(android.content.res.ColorStateList.valueOf(ui.accent));
        progress.setIndeterminateTintList(android.content.res.ColorStateList.valueOf(ui.accent));
        status=add(root,text(message,13,ui.sub,false),-1,5);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        result=add(root,stack(false),48,4);
        flex(result,ui.new Action("Open",Mark.OPEN,false,()->open(false)),48,0);
        flex(result,ui.new Action("Share",Mark.SHARE,false,()->open(true)),48,10);
        action=add(root,ui.new Action("",Mark.DOWNLOAD,true,()->{
            if(offer)checkForRetry();else perform();
        }),52,4);
        action.setMinimumHeight(dp(52));
        setContentView(root);
        switcher.slideFrom(previous);
        if(oldY>0)scroll.post(()->scroll.scrollTo(0,oldY));
        if(theme==1)getWindow().getDecorView().setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        else getWindow().getDecorView().setSystemUiVisibility(0);
        trim.duration=info==null||!batch.isEmpty()?0:info.duration;trim.start=a;trim.end=b;
        refresh();
    }

    private void rangeChanged(){
        updating=true;
        from.setText(stampValue(trim.start));to.setText(stampValue(trim.end));
        updating=false;
        selected.setText(trim.h3?Math.round((trim.end-trim.start)*24)+" frames":trim.clipped()?Core.time(trim.end-trim.start)+" selected":"Full length");
        showEstimate();
        boolean canReset=!saving && (trim.clipped()||trim.locked>0);
        if(reset.isEnabled()!=canReset){reset.setEnabled(canReset);ui.style(reset,false);}
        if(checking || offer){
            action.setIcon(checking?Mark.CANCEL:Mark.RESET);
            action.setText(checking?"Cancel":"Update and Retry");
            return;
        }
        action.setIcon(engine!=null?Mark.CANCEL:info==null || !next.isEmpty()?Mark.LINK:Mark.DOWNLOAD);
        String verb=info!=null&&info.local!=null?"Save ":"Download ";
        action.setText(engine!=null?"Cancel":!next.isEmpty()?"Read shared link":info==null?"Read link":
            !batch.isEmpty()?remaining()==0?"Finished":saved!=null?"Resume queue":"Download all":
            trim.h3?"Save H3 clip":asText?"Save transcript":instrumental?"Save instrumental":
            trim.clipped()?verb+"clip":audio?verb+audioExt.toUpperCase(java.util.Locale.ROOT):verb+"video");
    }
    private int remaining(){int n=0;for(Entry row:batch)if(row.media!=null&&row.saved==null)n++;return n;}
    private String stampValue(double n){
        return trim.locked==0?Core.time(n):Core.time(Math.round(n)).replace(".00","");
    }
    private void showEstimate(){
        if(estimate==null)return;
        estimate.setVisibility(View.GONE);
        if(info==null||trim.h3||asText||!batch.isEmpty())return;
        long n=info.estimate(job(info));
        if(n>0){estimate.setText("≈ "+Engine.size(n));estimate.setVisibility(View.VISIBLE);}
    }
    private void refresh(){
        boolean ready=info!=null,group=!batch.isEmpty(),local=ready&&info.local!=null;
        folderButton.setText(destination);folderButton.setEnabled(!saving);
        folderButton.setContentDescription("Save to "+destination+". Choose folder");
        link.setEnabled(!saving);paste.setEnabled(!saving);openFile.setEnabled(!saving);ui.style(paste,true);ui.style(openFile,false);
        headline.setText(group?batch.size()+" items":ready?info.title:engine!=null?"Reading…":"Paste a link or open a file");
        length.setVisibility(ready&&!group?View.VISIBLE:View.GONE);
        length.setText(ready?(info.duration>0?Core.time(info.duration):"Full length only"):"");
        editor.setVisibility(ready&&!group&&info.duration>0?View.VISIBLE:View.GONE);
        player.preview=preview;trim.preview=preview;
        trim.heat=ready?info.heat:new double[0];
        player.setEnabled(!saving);
        player.setVisibility(ready&&!group&&info.video?View.VISIBLE:View.GONE);
        if(ready&&preview!=null)player.drawStill();else player.poster.setImageDrawable(null);
        replay.setVisibility(ready&&info.peak>=0?View.VISIBLE:View.GONE);replay.setEnabled(!saving);
        queue.setVisibility(group?View.VISIBLE:View.GONE);
        if(group)drawQueue();
        h3.setEnabled(ready&&!group&&info.video&&info.duration>=56/24.-.000001&&!saving);
        h3.setVisibility(group?View.GONE:View.VISIBLE);ui.style(h3,trim.h3);
        normal.setVisibility(trim.h3?View.GONE:View.VISIBLE);profile.setVisibility(trim.h3?View.VISIBLE:View.GONE);
        if(trim.h3)for(int i=0;i<4;i++){
            rotations[i].setEnabled(!saving);ui.style(rotations[i],rotate==i*90);
            locks[i].setEnabled(!saving&&Core.snap(trim.duration,true,0,trim.duration,5+i)!=null);
            ui.style(locks[i],trim.locked==i+5);
        }
        video.update(!audio&&!asText,ready&&(group||info.video)&&!saving);
        sound.update(audio&&!asText,ready&&(group||info.audio)&&!saving);
        transcript.update(asText,ready&&(group||info.audio)&&!saving);
        video.setText("Video\n"+videoExt.toUpperCase(java.util.Locale.ROOT));sound.setText("Audio\n"+audioExt.toUpperCase(java.util.Locale.ROOT));
        trim.setEnabled(!saving);from.setEnabled(!saving);to.setEnabled(!saving);
        if(qualityIndex>=choices().length)qualityIndex=0;
        boolean showQuality=!asText&&!instrumental&&(!audio||audioExt.equals("mp3"))&&(!local||audio);
        quality.setVisibility(showQuality?View.VISIBLE:View.GONE);qualityLabel.setVisibility(quality.getVisibility());
        quality.setEnabled(ready&&!saving);quality.setText(choices()[qualityIndex]);
        quality.setContentDescription("Quality, "+quality.getText());
        vocals.setVisibility(audio&&!asText?View.VISIBLE:View.GONE);
        vocals.setEnabled(!saving);ui.decorate(vocals,null,instrumental?Mark.CHECK:null,ui.fg);ui.style(vocals,false);
        hint.setVisibility(asText||instrumental?View.VISIBLE:View.GONE);
        if(asText||instrumental){
            boolean installed=AudioTools.folder(this,asText).isDirectory();
            hint.setText((asText?"Whisper  ·  Plain text":"Instrumental  ·  192 kbps MP3")+
                (installed?"  ·  Offline":"\nFirst use downloads a "+(asText?"117":"36")+" MB model. Audio stays on this device."));
        }
        advanced.setEnabled(ready&&!saving);
        ui.style(quality,false);ui.style(advanced,false);
        result.setVisibility(saved==null?View.GONE:View.VISIBLE);
        progress.setVisibility(engine!=null?View.VISIBLE:View.GONE);
        status.setVisibility(status.getText().length()>0||engine!=null?View.VISIBLE:View.GONE);
        action.setEnabled((ready&&(!group||remaining()>0))||engine!=null||(!ready&&link.length()>0)||!next.isEmpty());
        ui.style(action,true);rangeChanged();
    }
    private void drawQueue(){
        StringBuilder text=new StringBuilder();int done=0,unknown=0;long bytes=0;
        for(int i=0;i<batch.size();i++){
            Entry row=batch.get(i);Engine.Info m=row.media;
            if(row.saved!=null)done++;
            long n=m==null?0:m.estimate(job(m));bytes+=n;if(n<=0)unknown++;
            text.append(row.saved!=null?"✓  ":(i+1)+".  ").append(m==null?"Unavailable":m.title).append("\n    ")
                .append(row.error!=null?row.error:row.saved!=null?"Saved":n==0?"Size unknown":"≈ "+Engine.size(n)).append("\n");
        }
        queueText.setText(done+" of "+batch.size()+" saved"+(bytes>0?"  ·  ≈ "+Engine.size(bytes):"")+(unknown==0?"":"  ·  "+unknown+" unknown")+"\n\n"+text);
    }
    private Engine.Job job(Engine.Info m){
        Engine.Job j=new Engine.Job();
        boolean group=!batch.isEmpty();
        j.h3=trim.h3&&!group;j.rotation=rotate;
        j.text=!j.h3&&asText;j.instrumental=!j.h3&&instrumental;
        j.audio=!j.h3&&(audio||!m.video);
        j.quality=j.h3||qualityIndex>=choices().length?"Best available":choices()[qualityIndex];
        if(group&&!j.audio&&!java.util.Arrays.asList(m.heights).contains(j.quality))j.quality="Best available";
        j.container=j.audio?audioExt:videoExt;j.folder=outputFolder;
        j.name=group?"":fileName;
        j.fast=!j.h3&&fast&&!j.audio;
        j.metadata=metadata&&!j.h3;j.rate=rate;j.retries=retries;
        if(!group&&(j.h3||trim.clipped())){j.start=trim.start;j.end=trim.end;}
        return j;
    }
    private void toggleH3(){
        unfocus();player.stop();
        if(!trim.h3){
            oldAudio=audio;oldText=asText;oldMusic=instrumental;oldStart=trim.start;oldEnd=trim.end;oldIndex=qualityIndex;
            asText=audio=instrumental=false;qualityIndex=0;rotate=0;
            trim.h3=true;trim.locked=0;
            double[] span=Core.snap(trim.duration,false,Math.min(trim.end,trim.start+345/24.),trim.start,0);
            if(span==null){trim.h3=false;return;}
            trim.start=span[0];trim.end=span[1];
        }else{
            trim.h3=false;trim.locked=0;rotate=0;trim.start=oldStart;trim.end=oldEnd;
            audio=oldAudio;asText=oldText;instrumental=oldMusic;qualityIndex=oldIndex;
        }
        trim.rotation=rotate;trim.invalidate();refresh();player.drawStill();
    }
    private void timeField(LinearLayout times,String label,EditText input,int gap,boolean stackLabel){
        LinearLayout pair=stack(stackLabel);
        flex(times,pair,-1,gap);
        TextView caption=text(label,14,ui.fg,true);
        if(!stackLabel)caption.setMinWidth((int)Math.ceil(caption.getPaint().measureText("Start")));
        pair.addView(caption,-2,-2);
        if(stackLabel)add(pair,input,48,0);else flex(pair,input,48,8);
    }
    private void mode(boolean isAudio){
        if(audio==isAudio&&!asText&&!instrumental)return;
        unfocus();asText=instrumental=false;audio=isAudio;qualityIndex=0;refresh();
    }
    private void textMode(){unfocus();audio=asText=true;instrumental=false;qualityIndex=0;refresh();}
    private String[] choices(){return audio?rates:info==null?new String[]{"Best available"}:info.heights;}
    private void destinationSheet(){
        LinearLayout pane=sheet("Save to");
        add(pane,choice("Downloads/Kitclip",outputFolder==null,()->{dialog.dismiss();setFolder(null);}),48,8);
        add(pane,ui.row("Choose folder",Mark.FOLDER,Mark.NEXT,()->{
            dialog.dismiss();
            try{startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION|
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),18);}
            catch(ActivityNotFoundException e){status.setText("No file picker available.");refresh();}
        }),48,4);
        add(pane,ui.row("Open Downloads",Mark.OPEN,null,()->{dialog.dismiss();openDownloads();}),48,4);
        showSheet();
    }
    private void setFolder(Uri folder){
        int flags=Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
        String label="Downloads/Kitclip";
        if(folder!=null){
            try{
                getContentResolver().takePersistableUriPermission(folder,flags);
                String tree=android.provider.DocumentsContract.getTreeDocumentId(folder);
                label=tree.substring(Math.max(tree.lastIndexOf('/'),tree.lastIndexOf(':'))+1);
                if(label.isEmpty())label="Selected folder";
            }catch(Exception e){status.setText("Choose a writable folder.");refresh();return;}
        }
        if(outputFolder!=null&&!outputFolder.equals(folder))try{
            getContentResolver().releasePersistableUriPermission(outputFolder,flags);
        }catch(SecurityException ignored){}
        outputFolder=folder;destination=label;
        getPreferences(0).edit().putString("tree",folder==null?"":folder.toString()).putString("dest",label).apply();
        refresh();
    }
    private void openDownloads(){
        try{startActivity(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));}
        catch(ActivityNotFoundException e){
            Toast.makeText(this,"Find your files in Downloads/Kitclip",Toast.LENGTH_SHORT).show();
        }
    }

    private void changeTheme(int chosen){
        unfocus();
        theme=chosen;
        if(theme!=1)night=theme;
        getPreferences(0).edit().putInt("theme",theme).putInt("night",night).apply();
        render();
    }
    private LinearLayout sheet(String title){
        unfocus();
        dialog=new Dialog(this);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        ScrollView content=new ScrollView(this);
        LinearLayout pane=stack(true);
        pane.setPadding(dp(16),dp(16),dp(16),dp(12));
        content.addView(pane);
        dialog.setContentView(content);
        Window window=dialog.getWindow();
        window.setBackgroundDrawable(ui.shape(ui.card,ui.rim,16));
        dialog.setTitle(title);
        add(pane,text(title,17,ui.fg,true),-1,0);
        return pane;
    }
    private void showSheet(){
        dialog.show();
        int width=getWindow().getDecorView().getWidth();
        dialog.getWindow().setLayout(Math.min(dp(380),width-dp(32)),-2);
    }
    private Button choice(String title,boolean chosen,Runnable click){
        Button b=ui.row(title,null,chosen?Mark.CHECK:null,click);
        b.setSelected(chosen);
        if(chosen){
            b.setBackground(new InsetDrawable(ui.shape(ui.selected,ui.sub,9),0,dp(4),0,dp(4)));
            b.setPadding(dp(11),0,dp(11),0);
        }
        return b;
    }
    private void settings(){
        LinearLayout pane=sheet("Settings");
        add(pane,text("Dark theme",14,ui.sub,true),-1,12);
        for(int index:new int[]{0,2}){
            Button b=choice(index==0?"Dark":"Catppuccin Mocha",night==index,()->{
                dialog.dismiss();changeTheme(index);
            });
            add(pane,b,48,6);
        }
        TextView note=add(pane,text(Updates.engine(this)+"  ·  Updated with Kitclip",14,ui.sub,false),-1,14);
        Button check=add(pane,ui.row("Check for updates",Mark.RESET,null,()->{}),48,4);
        check.setEnabled(engine==null && !checking);
        check.setOnClickListener(v->{
            Dialog current=dialog;
            check.setEnabled(false);check.setText("Checking…");
            checkRelease(tag->{
                if(!current.isShowing())return;
                check.setEnabled(true);
                check.setText("Check for updates");
                if(tag==null)note.setText("Could not check for updates. Try again.");
                else if(tag.isEmpty())note.setText("No newer Android release available.");
                else {
                    note.setText("Kitclip "+tag+" is available.");
                    check.setText("View update");
                    check.setOnClickListener(b->openRelease(tag,false));
                }
            });
        });
        showSheet();
    }
    private void chooseQuality(){
        LinearLayout pane=sheet("Quality");
        String[] values=choices();
        for(int i=0;i<values.length;i++){
            int index=i;
            add(pane,choice(values[i],qualityIndex==i,()->{
                qualityIndex=index;dialog.dismiss();refresh();
            }),48,4);
        }
        showSheet();
    }
    private void advancedOptions(){
        LinearLayout pane=sheet("Advanced options");
        add(pane,text("File name",14,ui.fg,true),-1,12);
        EditText name=add(pane,input("Use media title"),48,0);
        name.setContentDescription("File name");
        name.setText(fileName);
        name.setFilters(new InputFilter[]{new InputFilter.LengthFilter(56)});
        boolean[] copy={fast},embed={metadata};
        String[] types=audio?new String[]{"mp3","flac","wav"}:new String[]{"mp4","mkv"};
        String[] ext={audio?audioExt:videoExt};
        int[] limit={rate},tries={retries};
        if(!asText&&!instrumental){
            add(pane,text("Container",14,ui.fg,true),-1,10);
            Button container=add(pane,ui.row(ext[0].toUpperCase(java.util.Locale.ROOT),null,Mark.DOWN,()->{}),48,0);
            container.setOnClickListener(v->{
                ext[0]=types[(java.util.Arrays.asList(types).indexOf(ext[0])+1)%types.length];
                container.setText(ext[0].toUpperCase(java.util.Locale.ROOT));
            });
            Button meta=add(pane,ui.row("Include metadata",null,null,()->{}),48,0);
            ui.decorate(meta,null,embed[0]?Mark.CHECK:null,ui.fg);
            meta.setOnClickListener(v->{embed[0]=!embed[0];ui.decorate(meta,null,embed[0]?Mark.CHECK:null,ui.fg);});
        }
        if(info.local==null&&!trim.clipped()){
            Button speed=add(pane,ui.row("",null,Mark.DOWN,()->{}),48,0);
            Button retry=add(pane,ui.row("",null,Mark.DOWN,()->{}),48,0);
            Runnable render=()->{speed.setText("Speed  ·  "+(limit[0]==0?"Unlimited":limit[0]+" MB/s"));retry.setText("Retries  ·  "+tries[0]);};
            speed.setOnClickListener(v->{java.util.List<Integer> caps=java.util.Arrays.asList(0,1,2,5,10,25);
                limit[0]=caps.get((caps.indexOf(limit[0])+1)%caps.size());render.run();});
            retry.setOnClickListener(v->{tries[0]=(tries[0]+1)%11;render.run();});render.run();
        }
        if(!audio && !asText && (trim.clipped()||info.local!=null)){
            add(pane,text("Clip mode",14,ui.fg,true),-1,10);
            TextView hint=text("",13,ui.sub,false);
            Button mode=add(pane,ui.row("",Mark.CUT,null,()->{}),48,0);
            Runnable update=()->{
                mode.setText(copy[0]?"Fast":"Precise");
                mode.setContentDescription("Switch clip mode, currently "+mode.getText());
                hint.setText(copy[0]?"May start at an earlier keyframe.":"Re-encode for accurate cuts.");
            };
            mode.setOnClickListener(v->{copy[0]=!copy[0];update.run();});
            add(pane,hint,-1,0);
            update.run();
        }
        add(pane,ui.new Action("Done",Mark.CHECK,true,()->{
            fileName=name.getText().toString().trim();
            fast=copy[0];metadata=embed[0];if(audio)audioExt=ext[0];else videoExt=ext[0];rate=limit[0];retries=tries[0];dialog.dismiss();refresh();
        }),48,12);
        showSheet();
    }
    static ArrayList<String> links(String raw){
        LinkedHashSet<String> out=new LinkedHashSet<>();
        for(String part:raw.trim().split("\\s+")){
            String link=Core.paste(part.replaceAll("[,;]+$",""));
            if(!link.isEmpty())out.add(link);
        }
        if(out.size()<=1){
            String link=Core.paste(raw);
            if(!link.isEmpty()){out.clear();out.add(link);}
        }
        return new ArrayList<>(out);
    }
    private static Uri sharedFile(Intent intent){
        String mime=intent.getType();
        if(mime==null||!(mime.startsWith("video/")||mime.startsWith("audio/")))return null;
        Object incoming=Intent.ACTION_SEND.equals(intent.getAction())?intent.getParcelableExtra(Intent.EXTRA_STREAM):
            Intent.ACTION_VIEW.equals(intent.getAction())?intent.getData():null;
        return incoming instanceof Uri&&"content".equals(((Uri)incoming).getScheme())?(Uri)incoming:null;
    }
    private void pick(){
        unfocus();
        Intent open=new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
            .putExtra(Intent.EXTRA_MIME_TYPES,new String[]{"video/*","audio/*"});
        try{startActivityForResult(open,17);}catch(ActivityNotFoundException e){status.setText("No file picker available.");refresh();}
    }
    @Override public void onActivityResult(int request,int code,Intent data){
        super.onActivityResult(request,code,data);
        if(request==18&&code==RESULT_OK&&data!=null&&data.getData()!=null&&!saving)setFolder(data.getData());
        if(request==17&&code==RESULT_OK&&data!=null&&data.getData()!=null&&!saving)openLocal(data.getData());
    }
    private void openLocal(Uri uri){
        stop();unfocus();clearSource();url="";next="";saved=null;
        updating=true;link.setText("");updating=false;
        Engine task=start("Opening file…");
        worker.execute(()->{
            File dir=null;
            try{
                dir=Files.createTempDirectory(getCacheDir().toPath(),"source-").toFile();
                Engine.Info data=task.importFile(uri,dir);
                complete(task,dir,data,null);
            }catch(Exception ex){if(dir!=null)Engine.clean(dir);failed(task,ex);}
        });
    }
    private void clearSource(){
        player.stop();
        if(preview!=null){preview.close();preview=null;}
        File old=session;session=null;
        if(old!=null)previews.execute(()->Engine.clean(old));
        batch.clear();info=null;qualityIndex=rotate=0;
        asText=instrumental=audio=trim.h3=false;trim.locked=trim.rotation=0;
        trim.duration=trim.start=trim.end=0;trim.preview=null;fileName="";
    }
    private void accept(String text){
        String clean=String.join(" ",links(text));
        if(clean.isEmpty()){status.setText("Paste a video or audio link.");refresh();return;}
        next="";updating=true;link.setText(clean);updating=false;inspect();
    }
    private void stop(){
        handler.removeCallbacks(inspectLater);handler.removeCallbacks(timer);
        if(engine!=null)engine.cancel();
        engine=null;saving=false;checking=false;offer=false;checkId++;
    }
    private void drawStatus(){
        status.setText(currentStatus+"  ·  "+((SystemClock.elapsedRealtime()-began)/1000)+"s");
        java.util.regex.Matcher m=java.util.regex.Pattern.compile("(\\d+(?:\\.\\d+)?)%").matcher(currentStatus);
        if(m.find()){progress.setIndeterminate(false);progress.setProgress(Math.min(100,Math.round(Float.parseFloat(m.group(1)))));}
        else progress.setIndeterminate(true);
    }
    private void prime(){
        if(idle!=null||isFinishing()||isDestroyed())return;
        Engine ready=task();
        idle=ready;
        worker.execute(ready::prime);
        handler.postDelayed(()->{if(idle==ready){idle=null;ready.cancel();}},120000);
    }
    private Engine task(){
        return new Engine(this,new Engine.Progress(){
            public void show(String s){handler.post(()->{if(engine!=null&&engine.progress==this){currentStatus=s;drawStatus();}});}
        });
    }
    private Engine start(String message){return start(message,false);}
    private Engine start(String message,boolean warm){
        offer=false;began=SystemClock.elapsedRealtime();currentStatus=message;
        Engine e=warm&&idle!=null?idle:task();
        if(idle!=null&&idle!=e)idle.cancel();
        idle=null;
        engine=e;handler.removeCallbacks(timer);timer.run();refresh();return e;
    }
    private void inspect(){
        if(saving)return;
        stop();
        ArrayList<String> input=links(link.getText().toString());
        if(input.isEmpty()){status.setText("Enter a valid link.");refresh();return;}
        String source=String.join(" ",input);
        unfocus();clearSource();url=source;saved=null;
        JSONObject pending=resume;resume=null;
        boolean multi=input.size()>1||Engine.playlist(input.get(0));
        Engine task=start(multi?"Reading queue…":"Reading link…",!multi&&!Engine.direct(input.get(0)));
        worker.execute(()->{
            try{
                if(multi){
                    LinkedHashSet<String> all=new LinkedHashSet<>();
                    for(String u:input){
                        task.check();
                        if(Engine.playlist(u))all.addAll(task.expand(u));else all.add(u);
                    }
                    ArrayList<Entry> list=new ArrayList<>();
                    Engine.Info first=null;int bytes=0;
                    ArrayList<String> urls=new ArrayList<>(all);
                    java.util.Map<String,Engine.Info> group=null;
                    for(String u:urls){
                        task.check();int n=list.size();
                        if(n%4==0)group=task.many(urls.subList(n,Math.min(n+4,urls.size())));
                        Entry item=new Entry(u);list.add(item);
                        task.progress.show("Checking sizes  ·  "+list.size()+" of "+all.size());
                        try{
                            Engine.Info m=group.get(u);if(m==null)m=task.inspect(u);item.media=m;
                            if(first==null||!first.video&&m.video)first=m;
                            bytes+=m.meta.toString().length();
                            if(bytes>6000000){
                                for(String key:new String[]{"formats","http_headers","requested_formats","requested_downloads","automatic_captions","extractor_key","subtitles","thumbnails"})m.meta.remove(key);
                            }
                        }catch(Exception ex){task.check();item.error="Unavailable";}
                    }
                    if(first==null)throw new Engine.Failure("No playable items found.");
                    Engine.Info ref=first;
                    handler.post(()->{
                        if(engine!=task)return;
                        batch.addAll(list);engine=null;info=ref;audio=!ref.video;
                        status.setText("Review the queue before downloading.");refresh();
                        if(pending!=null&&pending.optBoolean("download"))restoreClip(pending);
                    });
                }else{
                    Engine.Info data=task.inspect(source);
                    File dir=Files.createTempDirectory(getCacheDir().toPath(),"source-").toFile();
                    complete(task,dir,data,pending);
                }
            }catch(Exception e){failed(task,e);}
        });
    }
    private void complete(Engine task,File dir,Engine.Info data,JSONObject pending){
        handler.post(()->{
            if(task!=engine){Engine.clean(dir);return;}
            session=dir;engine=null;info=data;audio=!data.video;
            if(data.video&&data.duration>0){
                Preview current=new Preview(info,new Engine(this,s->{}),dir,previews,()->{
                    if(preview!=null&&preview.info==data){player.drawStill();trim.invalidate();}
                });
                preview=current;
            }
            status.setText("");trim.reset(data.duration);refresh();
            if(preview!=null)preview.begin();
            if(pending!=null&&pending.optBoolean("download"))restoreClip(pending);
        });
    }
    private void failed(Engine task,Exception e){
        handler.post(()->{
            if(task!=engine)return;
            engine=null;saving=false;
            showFailure(e);
        });
    }
    void showFailure(Exception e){
        offer=next.isEmpty() && e instanceof Engine.Failure && Engine.EXTRACTOR.equals(e.getMessage());
        status.setText(e instanceof Engine.Failure?e.getMessage():"Could not complete this request.");
        refresh();
    }
    private void checkRelease(java.util.function.Consumer<String> done){
        worker.execute(()->{
            String result;
            try{result=releaseCheck.call();}catch(Exception e){result=null;}
            String tag=result;
            handler.post(()->{if(!isFinishing() && !isDestroyed())done.accept(tag);});
        });
    }
    private void checkForRetry(){
        int token=++checkId;
        offer=false;checking=true;saving=true;
        status.setText("Checking for a Kitclip update…");refresh();
        checkRelease(tag->{
            if(token!=checkId)return;
            checking=false;saving=false;
            if(!next.isEmpty()){
                status.setText("New shared link ready.");refresh();return;
            }
            if(tag==null){
                offer=true;status.setText("Could not check for updates. Try again.");refresh();
            }else if(tag.isEmpty()){
                perform();
            }else openRelease(tag,true);
        });
    }
    private void openRelease(String tag,boolean retry){
        try{
            if(retry){
                JSONObject job=new JSONObject().put("url",url).put("download",info!=null)
                    .put("name",fileName).put("audio",audio).put("fast",fast)
                    .put("quality",choices()[qualityIndex]).put("start",trim.start)
                    .put("end",trim.clipped()||trim.h3?trim.end:0)
                    .put("h3",trim.h3).put("rotate",rotate).put("lock",trim.locked).put("text",asText).put("music",instrumental)
                    .put("vExt",videoExt).put("aExt",audioExt).put("metadata",metadata).put("rate",rate).put("retries",retries);
                Updates.pending(this).edit().putLong("created",System.currentTimeMillis())
                    .putLong("version",Updates.version(this)).putString("job",job.toString()).apply();
                status.setText("Install the update and reopen Kitclip within 30 minutes to retry.");
                refresh();
            }
            startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse(Updates.RELEASES+tag)));
        }catch(ActivityNotFoundException|JSONException e){
            if(retry){Updates.pending(this).edit().clear().apply();offer=true;refresh();}
            Toast.makeText(this,"Could not open the update page.",Toast.LENGTH_SHORT).show();
        }
    }
    @Override protected void onResume(){
        super.onResume();
        // Returning without installing cancels the handoff.
        if(Updates.pending(this).contains("job")){
            Updates.pending(this).edit().clear().apply();
            status.setText("Update not installed. You can retry the original request.");refresh();
        }
    }
    private void restoreClip(JSONObject job){
        audio=job.optBoolean("audio");
        fast=job.optBoolean("fast");
        asText=job.optBoolean("text");instrumental=job.optBoolean("music");
        videoExt=job.optString("vExt","mp4");audioExt=job.optString("aExt","mp3");
        metadata=job.optBoolean("metadata");rate=job.optInt("rate");retries=job.optInt("retries",2);
        fileName=job.optString("name");
        int q=java.util.Arrays.asList(choices()).indexOf(job.optString("quality"));
        double a=job.optDouble("start",0), b=job.optDouble("end",0);
        if(q<0 || (audio?!info.audio:!info.video) || b>info.duration || (b>0 && a>=b)){
            audio=!info.video;qualityIndex=0;
            status.setText("The source changed. Check the format and clip range.");refresh();return;
        }
        qualityIndex=q;
        if(b>0){trim.move(false,b);trim.move(true,a);}
        if(job.optBoolean("h3")&&info.video&&b>0){toggleH3();rotate=trim.rotation=job.optInt("rotate");
            trim.locked=job.optInt("lock");trim.start=a;trim.end=b;}
        refresh();perform();
    }
    private void perform(){
        if(engine!=null||checking){stop();status.setText("Cancelled");refresh();return;}
        if(!next.isEmpty()){String pending=next;next="";accept(pending);return;}
        if(info==null){inspect();return;}
        unfocus();player.stop();saving=true;saved=null;
        Engine.Info media=info;
        Engine.Job request=job(media);
        final ArrayList<Entry> list=new ArrayList<>(batch);
        final ArrayList<Engine.Job> jobs=new ArrayList<>();
        for(Entry row:list)jobs.add(row.media==null?null:job(row.media));
        Engine task=start(media.local==null?"Opening streams…":"Opening recording…");
        worker.execute(()->{
            try{
                if(!list.isEmpty()){
                    for(int i=0;i<list.size();i++){
                        task.check();Entry row=list.get(i);
                        if(row.media==null||row.saved!=null)continue;
                        task.setItem(i,list.size());task.progress.show("Starting "+(i+1)+" of "+list.size());
                        try{
                            Uri result=task.save(row.media,jobs.get(i));
                            handler.post(()->{if(batch.contains(row)){row.saved=result;row.error=null;saved=result;drawQueue();}});
                        }catch(Exception e){
                            task.check();handler.post(()->{if(batch.contains(row)){row.error="Failed  ·  Tap resume to retry";drawQueue();}});
                        }
                    }
                    handler.post(()->{
                        if(task!=engine)return;
                        engine=null;saving=false;int n=0;for(Entry row:batch)if(row.saved!=null)n++;
                        status.setText(n+" of "+list.size()+" saved to "+destination);refresh();
                    });
                }else{
                    Uri uri=task.save(media,request);
                    handler.post(()->{
                        if(task!=engine)return;
                        saved=uri;engine=null;saving=false;
                        status.setText("Saved to "+destination+"  ·  "+String.format(java.util.Locale.ROOT,"%.1fs",(SystemClock.elapsedRealtime()-began)/1000.));refresh();
                    });
                }
            }catch(Exception e){failed(task,e);}
        });
    }
    private void open(boolean share){
        if(saved==null)return;
        String mime=getContentResolver().getType(saved);
        Intent i=share?new Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM,saved):
                new Intent(Intent.ACTION_VIEW).setDataAndType(saved,mime);
        i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try{ startActivity(share?Intent.createChooser(i,"Share"):i); }
        catch(ActivityNotFoundException e){status.setText("No compatible app found.");refresh();}
    }
    @Override protected void onPause(){player.stop();if(idle!=null){idle.cancel();idle=null;}super.onPause();}
    @Override protected void onDestroy(){
        if(dialog!=null)dialog.dismiss();if(idle!=null)idle.cancel();stop();clearSource();previews.shutdown();worker.shutdownNow();super.onDestroy();
    }
}
