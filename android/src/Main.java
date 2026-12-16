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
import org.json.*;

public final class Main extends Activity {
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final Runnable inspectLater=()->inspect();
    private int theme,night;
    private Controls ui;
    private String url="", next="", fileName="";
    private Engine.Info info;
    private Engine engine;
    private boolean saving, audio, fast, updating;
    private boolean offer, checking;
    private int checkId;
    private JSONObject resume;
    Callable<String> releaseCheck=()->Updates.check(Updates.version(this));
    private int qualityIndex;
    Uri saved;
    private EditText link, from, to;
    private TextView headline, length, status, selected;
    private Button quality, advanced;
    private Controls.Action paste,action,reset;
    private Controls.Format video,sound;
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
            if(!focus && trim!=null && !updating){
                double value=Core.parse(t.getText().toString());
                if(value<0){status.setText("Enter seconds or minutes and seconds.");rangeChanged();}
                else trim.move(first,value);
            }
        });
        return t;
    }

    @Override protected void onCreate(Bundle state){
        super.onCreate(state);
        theme=getPreferences(0).getInt("theme",0);
        night=getPreferences(0).getInt("night",theme==2?2:0);
        render();
        String shared=shared(getIntent());
        JSONObject job=Updates.take(this);
        if(!shared.isEmpty()) accept(shared);
        else if(job!=null && Intent.ACTION_MAIN.equals(getIntent().getAction())){
            resume=job;
            accept(job.optString("url"));
        }
    }
    static String shared(Intent i){
        if(!Intent.ACTION_SEND.equals(i.getAction()) || !"text/plain".equals(i.getType())) return "";
        CharSequence text=i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        return text==null?"":Core.paste(text.toString());
    }
    @Override protected void onNewIntent(Intent incoming){
        super.onNewIntent(incoming);
        if(dialog!=null)dialog.dismiss();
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
                    stop();next="";info=null;qualityIndex=0;saved=null;status.setText("");refresh();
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
        LinearLayout metadata=add(source,stack(false),-1,3);
        metadata.setPadding(dp(1),0,dp(1),dp(4));
        headline=text("",15,ui.fg,true);
        flex(metadata,headline,-1,0);
        headline.setMaxLines(2);headline.setEllipsize(TextUtils.TruncateAt.END);
        length=text("",13,ui.sub,false);
        length.setPadding(dp(10),0,0,0);
        metadata.addView(length,-2,-2);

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
        reset=ui.new Action("Reset",Mark.RESET,false,()->{unfocus();trim.reset(info.duration);});
        cap.addView(reset,-2,dp(48));
        trim=add(editor,new Timeline(this,ui.accent,ui.card,ui.line,this::rangeChanged),52,0);
        trim.setTag("timeline");
        LinearLayout times=add(editor,stack(false),-1,0);
        from=stamp(true);to=stamp(false);
        timeField(times,"Start",from,0,narrow);
        timeField(times,"End",to,14,narrow);
        if(narrow)add(editor,selected,-1,2);

        LinearLayout options=panel(body);
        add(options,text("Download options",16,ui.fg,true),-1,6);
        add(options,text("Format",14,ui.fg,true),-1,12);
        LinearLayout formats=add(options,stack(false),-1,6);
        video=ui.new Format("Video","MP4",()->mode(false));
        sound=ui.new Format("Audio","MP3",()->mode(true));
        flex(formats,video,-1,0);flex(formats,sound,-1,10);
        add(options,text("Quality",14,ui.fg,true),-1,12);
        quality=add(options,ui.row("",null,Mark.DOWN,this::chooseQuality),48,0);
        advanced=add(options,ui.row("Advanced options",Mark.SLIDERS,Mark.NEXT,this::advancedOptions),48,0);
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
        Button folder=ui.row("Downloads/Kitclip",Mark.FOLDER,Mark.OPEN,this::openDownloads);
        folder.setContentDescription("Save to Downloads/Kitclip. Open Downloads");
        folder.setTextSize(13);
        flex(footer,folder,48,12);
        View separator=add(root,new View(this),1,6);
        separator.setBackgroundColor(ui.line);
        status=add(root,text(message,14,ui.sub,false),-1,6);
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
        trim.duration=info==null?0:info.duration;trim.start=a;trim.end=b;
        refresh();
    }

    private void rangeChanged(){
        updating=true;
        from.setText(Core.time(trim.start));to.setText(Core.time(trim.end));
        updating=false;
        selected.setText(trim.clipped()?Core.time(trim.end-trim.start)+" selected":"Full length");
        boolean canReset=!saving && trim.clipped();
        if(reset.isEnabled()!=canReset){reset.setEnabled(canReset);ui.style(reset,false);}
        if(checking || offer){
            action.setIcon(checking?Mark.CANCEL:Mark.RESET);
            action.setText(checking?"Cancel":"Update and Retry");
            return;
        }
        action.setIcon(engine!=null?Mark.CANCEL:info==null || !next.isEmpty()?Mark.LINK:Mark.DOWNLOAD);
        action.setText(!next.isEmpty() && engine==null?"Read shared link":saving?"Cancel":engine!=null?"Cancel":info==null?"Read link":
                trim.clipped()?"Download clip":audio?"Download MP3":"Download video");
    }
    private void refresh(){
        boolean ready=info!=null;
        link.setEnabled(!saving);paste.setEnabled(!saving);ui.style(paste,true);
        headline.setText(ready?info.title:engine!=null?"Reading link…":"Share a link to Kitclip");
        length.setVisibility(ready?View.VISIBLE:View.GONE);
        length.setText(ready?(info.duration>0?Core.time(info.duration):"Full length only"):"");
        editor.setVisibility(ready && info.duration>0?View.VISIBLE:View.GONE);
        video.update(!audio,ready && info.video && !saving);
        sound.update(audio,ready && info.audio && !saving);
        trim.setEnabled(!saving);from.setEnabled(!saving);to.setEnabled(!saving);
        quality.setEnabled(ready && !saving);
        quality.setText(choices()[qualityIndex]);
        quality.setContentDescription("Quality, "+quality.getText());
        advanced.setEnabled(ready && !saving);
        ui.style(quality,false);ui.style(advanced,false);
        result.setVisibility(saved==null?View.GONE:View.VISIBLE);
        status.setVisibility(status.getText().length()>0 || engine!=null?View.VISIBLE:View.GONE);
        action.setEnabled(ready || engine!=null || link.length()>0);
        ui.style(action,true);rangeChanged();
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
        if(audio==isAudio)return;
        unfocus();audio=isAudio;qualityIndex=0;refresh();
    }
    private String[] choices(){return audio?rates:info==null?new String[]{"Best available"}:info.heights;}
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
        boolean[] copy={fast};
        if(!audio && trim.clipped()){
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
            fast=copy[0];dialog.dismiss();
        }),48,12);
        showSheet();
    }
    private void accept(String text){
        String clean=Core.paste(text);
        if(clean.isEmpty()){status.setText("Paste a video or audio link.");refresh();return;}
        next="";updating=true;link.setText(clean);updating=false;inspect();
    }
    private void stop(){
        handler.removeCallbacks(inspectLater);
        if(engine!=null) engine.cancel();
        engine=null;saving=false;checking=false;offer=false;checkId++;
    }
    private Engine start(String message){
        offer=false;
        status.setText(message);
        Engine e=new Engine(this,s->handler.post(()->{if(engine!=null)status.setText(s);}));
        engine=e;refresh();return e;
    }
    private void inspect(){
        if(saving)return;
        stop();
        String source=Core.paste(link.getText().toString());
        if(source.isEmpty()){status.setText("Enter a valid link.");refresh();return;}
        unfocus();info=null;if(!source.equals(url))fileName="";url=source;qualityIndex=0;saved=null;
        JSONObject pending=resume;resume=null;
        Engine task=start("Reading link…");
        worker.execute(()->{
            try{
                Engine.Info data=task.inspect(source);
                handler.post(()->{
                    if(task!=engine)return;
                    engine=null;info=data;audio=!data.video;
                    status.setText("");trim.reset(data.duration);refresh();
                    if(pending!=null && pending.optBoolean("download"))restoreClip(pending);
                });
            }catch(Exception e){failed(task,e);}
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
                    .put("end",trim.clipped()?trim.end:0);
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
        fileName=job.optString("name");
        int q=java.util.Arrays.asList(choices()).indexOf(job.optString("quality"));
        double a=job.optDouble("start",0), b=job.optDouble("end",0);
        if(q<0 || (audio?!info.audio:!info.video) || b>info.duration || (b>0 && a>=b)){
            audio=!info.video;qualityIndex=0;
            status.setText("The source changed. Check the format and clip range.");refresh();return;
        }
        qualityIndex=q;
        if(b>0){trim.move(false,b);trim.move(true,a);}
        refresh();perform();
    }
    private void perform(){
        if(engine!=null || checking){stop();status.setText("Cancelled");refresh();return;}
        if(!next.isEmpty()){String pending=next;next="";accept(pending);return;}
        if(info==null){inspect();return;}
        unfocus();saving=true;saved=null;
        final String title=fileName.isEmpty()?info.title:fileName,source=url,q=choices()[qualityIndex];
        final boolean mp3=audio,precise=!fast;
        final double a=trim.start,b=trim.clipped()?trim.end:0;
        Engine task=start("Preparing download…");
        worker.execute(()->{
            try{
                Uri uri=task.save(source,title,mp3,q,a,b,precise);
                handler.post(()->{
                    if(task!=engine)return;
                    saved=uri;engine=null;saving=false;status.setText("Saved to Downloads/Kitclip");refresh();

                });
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
    @Override protected void onDestroy(){if(dialog!=null)dialog.dismiss();stop();worker.shutdownNow();super.onDestroy();}
}
