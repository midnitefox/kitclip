package io.github.midnitefox.kitclip;

import android.app.*;
import android.content.*;
import android.content.res.ColorStateList;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.*;
import java.util.concurrent.*;

public final class Main extends Activity {
    private static final String[] THEMES={"Dark","Light","Mocha"};
    private static final int[][] COLORS={
        {0xff09090b,0xff19191b,0xff242427,0xff414146,0xfff4f4f5,0xffaaaab4,0xffe4e4e7},
        {0xfff4f4f5,0xffffffff,0xfffafafa,0xffdedee3,0xff18181b,0xff5b5b64,0xff18181b},
        {0xff11111b,0xff1e1e2e,0xff313244,0xff585b70,0xffcdd6f4,0xffbac2de,0xffcba6f7}
    };
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final Runnable inspectLater=()->inspect();
    private int theme, bg, card, field, stroke, fg, muted, accent;
    private String url="", next="";
    private Engine.Info info;
    private Engine engine;
    private boolean saving, audio, fast, updating;
    private int qualityIndex;
    private Uri saved;
    private EditText link, from, to;
    private TextView headline, length, status, selected;
    private Button paste, action, video, sound, quality, cut, reset;
    private Timeline trim;
    private LinearLayout options, editor, result;
    private final String[] rates={"192 kbps","128 kbps","320 kbps"};

    private int dp(int x){return Math.round(getResources().getDisplayMetrics().density*x);}
    private GradientDrawable shape(int fill, int edge, int radius){
        GradientDrawable d=new GradientDrawable();
        d.setColor(fill); d.setStroke(dp(1),edge); d.setCornerRadius(dp(radius));
        return d;
    }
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
        LinearLayout l=add(parent,stack(true),-1,12);
        l.setBackground(shape(card,stroke,16));
        l.setPadding(dp(16),dp(13),dp(16),dp(13));
        return l;
    }
    private TextView text(String value,int size,int color,boolean bold){
        TextView t=new TextView(this);
        t.setText(value);t.setTextSize(size);t.setTextColor(color);t.setGravity(Gravity.CENTER_VERTICAL);
        if(bold)t.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
        return t;
    }
    private void style(Button b,boolean active){
        b.setTextColor(active?bg:fg);
        b.setBackground(new android.graphics.drawable.RippleDrawable(ColorStateList.valueOf(0x44808080),
                shape(active?accent:field,active?accent:stroke,11),null));
        b.setAlpha(b.isEnabled()?1f:.5f);
    }
    private Button button(String title, Runnable click){
        Button b=new Button(this);
        b.setText(title); b.setAllCaps(false);b.setTextSize(15);b.setPadding(dp(10),0,dp(10),0);
        b.setMinimumWidth(0);b.setMinWidth(0);b.setGravity(Gravity.CENTER);
        b.setOnClickListener(v->click.run());style(b,false);return b;
    }
    private EditText input(String hint){
        EditText e=new EditText(this);
        e.setSingleLine(true);e.setTextSize(15);e.setTextColor(fg);e.setHintTextColor(muted);
        e.setBackground(shape(field,stroke,11));e.setPadding(dp(10),0,dp(10),0);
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
        render();
        String shared=shared(getIntent());
        if(!shared.isEmpty()) accept(shared);
    }
    static String shared(Intent i){
        if(!Intent.ACTION_SEND.equals(i.getAction()) || !"text/plain".equals(i.getType())) return "";
        CharSequence text=i.getCharSequenceExtra(Intent.EXTRA_TEXT);
        return text==null?"":Core.paste(text.toString());
    }
    @Override protected void onNewIntent(Intent incoming){
        super.onNewIntent(incoming);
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
        int[] c=COLORS[theme];
        bg=c[0];card=c[1];field=c[2];stroke=c[3];fg=c[4];muted=c[5];accent=c[6];
        getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(bg));
        LinearLayout root=stack(true);
        root.setBackgroundColor(bg);root.setFocusableInTouchMode(true);
        root.setOnApplyWindowInsetsListener((v,in)->{
            v.setPadding(in.getSystemWindowInsetLeft()+dp(16),in.getSystemWindowInsetTop()+dp(8),
                         in.getSystemWindowInsetRight()+dp(16),in.getSystemWindowInsetBottom()+dp(12));
            return in;
        });
        LinearLayout header=add(root,stack(false),52,0);
        ImageView fox=new ImageView(this);
        fox.setImageResource(theme==0?R.drawable.fox:theme==1?R.drawable.fox_light:R.drawable.fox_mocha);
        header.addView(fox,dp(32),dp(32));
        flex(header,text("Kitclip",23,fg,true),48,10);
        Button themeButton=button(THEMES[theme],()->{
            unfocus();
            theme=(theme+1)%3;getPreferences(0).edit().putInt("theme",theme).apply();render();
        });
        themeButton.setContentDescription("Change theme, currently "+THEMES[theme]);
        header.addView(themeButton,dp(86),dp(48));
        ScrollView scroll=new ScrollView(this);
        root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        LinearLayout body=stack(true);
        scroll.addView(body,new ScrollView.LayoutParams(-1,-2));
        LinearLayout source=panel(body);
        LinearLayout row=add(source,stack(false),48,0);
        link=input("Video or audio link");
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
        paste=button("Paste",()->{
            ClipData data=getSystemService(android.content.ClipboardManager.class).getPrimaryClip();
            CharSequence value=data!=null && data.getItemCount()>0?data.getItemAt(0).getText():null;
            accept(value==null?"":value.toString());
        });
        LinearLayout.LayoutParams pp=new LinearLayout.LayoutParams(dp(74),dp(48));
        pp.leftMargin=dp(8);row.addView(paste,pp);
        headline=add(source,text("",17,fg,true),-1,12);
        headline.setMaxLines(3);headline.setEllipsize(TextUtils.TruncateAt.END);
        length=add(source,text("",14,muted,false),-1,3);

        editor=panel(body);
        LinearLayout cap=add(editor,stack(false),48,0);
        flex(cap,text("Clip range",17,fg,true),48,0);
        reset=button("Reset",()->{unfocus();trim.reset(info.duration);});
        cap.addView(reset,dp(72),dp(48));
        trim=add(editor,new Timeline(this,accent,card,stroke,this::rangeChanged),66,3);
        trim.setTag("timeline");
        LinearLayout names=add(editor,stack(false),-1,0);
        flex(names,text("Start",13,muted,false),-1,0);
        flex(names,text("End",13,muted,false),-1,12);
        LinearLayout times=add(editor,stack(false),48,5);
        from=stamp(true);to=stamp(false);flex(times,from,48,0);flex(times,to,48,12);
        selected=add(editor,text("",14,muted,false),-1,12);selected.setGravity(Gravity.CENTER);

        options=panel(body);
        add(options,text("Download options",17,fg,true),-1,0);
        LinearLayout formats=add(options,stack(false),48,14);
        video=button("Video",()->mode(false));sound=button("Audio",()->mode(true));
        flex(formats,video,48,0);flex(formats,sound,48,10);
        LinearLayout choices=add(options,stack(false),48,10);
        quality=button("",this::chooseQuality);
        flex(choices,quality,48,0);
        cut=button("",()->{fast=!fast;refresh();});
        LinearLayout.LayoutParams cp=new LinearLayout.LayoutParams(dp(105),dp(48));
        cp.leftMargin=dp(10);choices.addView(cut,cp);
        add(options,text("Save to  ·  Downloads/Kitclip",14,muted,false),-1,14);
        status=add(root,text(message,14,muted,false),-1,10);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        result=add(root,stack(false),48,10);
        flex(result,button("Open",()->open(false)),48,0);
        flex(result,button("Share",()->open(true)),48,10);
        action=add(root,button("",this::perform),52,10);
        setContentView(root);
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
        reset.setEnabled(!saving && trim.clipped());style(reset,false);
        boolean showCut=trim.clipped() && !audio;
        cut.setVisibility(showCut?View.VISIBLE:View.GONE);
        quality.setText((showCut?"":"Quality   ·   ")+choices()[qualityIndex]+"   ▾");
        quality.setContentDescription("Choose quality, "+choices()[qualityIndex]);
        action.setText(!next.isEmpty() && engine==null?"Read shared link":saving?"Cancel":engine!=null?"Cancel":info==null?"Read link":
                trim.clipped()?"Download clip":audio?"Download MP3":"Download video");
    }
    private void refresh(){
        boolean ready=info!=null;
        link.setEnabled(!saving);paste.setEnabled(!saving);
        headline.setText(ready?info.title:engine!=null?"Reading link…":"Share a link to Kitclip");
        length.setText(ready?(info.duration>0?Core.time(info.duration):"Full download only"):
                "YouTube, Instagram, TikTok, Facebook, X and other yt-dlp sites.");
        editor.setVisibility(ready && info.duration>0?View.VISIBLE:View.GONE);
        video.setEnabled(ready && info.video && !saving); style(video,!audio);
        sound.setEnabled(ready && info.audio && !saving); style(sound,audio);
        trim.setEnabled(!saving);from.setEnabled(!saving);to.setEnabled(!saving);
        quality.setEnabled(ready && !saving); cut.setEnabled(!saving);
        style(quality,false);
        cut.setText(fast?"Fast":"Precise");
        cut.setContentDescription("Switch cut mode, currently "+cut.getText());
        result.setVisibility(saved==null?View.GONE:View.VISIBLE);
        status.setVisibility(status.getText().length()>0 || engine!=null?View.VISIBLE:View.GONE);
        action.setEnabled(ready || engine!=null || link.length()>0);
        style(action,true);rangeChanged();
    }
    private void mode(boolean isAudio){audio=isAudio;qualityIndex=0;refresh();}
    private String[] choices(){return audio?rates:info==null?new String[]{"Best available"}:info.heights;}
    private void chooseQuality(){
        new AlertDialog.Builder(this,theme==1?android.R.style.Theme_Material_Light_Dialog_Alert:
              android.R.style.Theme_Material_Dialog_Alert).setTitle("Quality")
              .setSingleChoiceItems(choices(),qualityIndex,(dialog,i)->{qualityIndex=i;dialog.dismiss();refresh();})
              .show();
    }
    private void accept(String text){
        String clean=Core.paste(text);
        if(clean.isEmpty()){status.setText("Paste a video or audio link.");refresh();return;}
        next="";updating=true;link.setText(clean);updating=false;inspect();
    }
    private void stop(){
        handler.removeCallbacks(inspectLater);
        if(engine!=null) engine.cancel();
        engine=null;saving=false;
    }
    private Engine start(String message){
        status.setText(message);
        Engine e=new Engine(this,s->handler.post(()->{if(engine!=null)status.setText(s);}));
        engine=e;refresh();return e;
    }
    private void inspect(){
        if(saving)return;
        stop();
        String source=Core.paste(link.getText().toString());
        if(source.isEmpty()){status.setText("Enter a valid link.");refresh();return;}
        unfocus();info=null;url=source;qualityIndex=0;saved=null;
        Engine task=start("Reading link…");
        worker.execute(()->{
            try{
                Engine.Info data=task.inspect(source);
                handler.post(()->{
                    if(task!=engine)return;
                    engine=null;info=data;audio=!data.video;
                    status.setText("");trim.reset(data.duration);refresh();
                });
            }catch(Exception e){failed(task,e);}
        });
    }
    private void failed(Engine task,Exception e){
        handler.post(()->{
            if(task!=engine)return;
            engine=null;saving=false;
            status.setText(e instanceof Engine.Failure?e.getMessage():"Could not complete this request.");
            refresh();
        });
    }
    private void perform(){
        if(engine!=null){stop();status.setText("Cancelled");refresh();return;}
        if(!next.isEmpty()){String pending=next;next="";accept(pending);return;}
        if(info==null){inspect();return;}
        unfocus();saving=true;saved=null;
        final String title=info.title,source=url,q=choices()[qualityIndex];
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
    @Override protected void onDestroy(){stop();worker.shutdownNow();super.onDestroy();}
}
