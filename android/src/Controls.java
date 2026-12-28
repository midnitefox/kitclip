package io.github.midnitefox.kitclip;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.*;
import android.graphics.drawable.*;
import android.text.TextUtils;
import android.view.Gravity;
import android.widget.*;

import static io.github.midnitefox.kitclip.Glyph.Mark;

// These are the desktop Palette values in src/view.rs, in the same order.
final class Controls {
    private static final int[][] PALETTES={
        {0x09090b,0x19191b,0x202023,0x232326,0xf4f4f5,0xaaaab4,0x303034,0x424247,0x323236,0x2d2d30,0xe4e4e7,0x111113,0x74747e},
        {0xf4f4f5,0xffffff,0xfafafa,0xffffff,0x18181b,0x666670,0xe2e2e7,0xdadade,0xededf0,0xf2f2f3,0x18181b,0xffffff,0x8a8a93},
        {0x181825,0x1e1e2e,0x242438,0x29293e,0xcdd6f4,0xa6adc8,0x343449,0x45475a,0x39394f,0x353348,0xcba6f7,0x1e1e2e,0x7f849c}
    };
    final int bg,card,foot,input,fg,sub,line,rim,over,selected,accent,on,muted;
    private final Context context;
    private final float unit;

    Controls(Context context,int theme){
        this.context=context;
        unit=context.getResources().getDisplayMetrics().density;
        int[] p=PALETTES[theme].clone();
        for(int i=0;i<p.length;i++)p[i]|=0xff000000;
        bg=p[0];card=p[1];foot=p[2];input=p[3];fg=p[4];sub=p[5];line=p[6];rim=p[7];
        over=p[8];selected=p[9];accent=p[10];on=p[11];muted=p[12];
    }

    int dp(int n){return Math.round(n*unit);}
    GradientDrawable shape(int fill,int border,int radius){
        GradientDrawable d=new GradientDrawable();
        d.setColor(fill);
        d.setStroke(Math.max(1,Math.round(.65f*unit)),border);
        d.setCornerRadius(dp(radius));
        return d;
    }
    private Drawable tap(int fill,int border,int corner,int horizontal,int vertical){
        // Shrink the painted surface only. Adjacent hit rectangles never overlap.
        Drawable face=shape(fill,border,corner);
        Drawable focus=shape(fill,accent,corner);
        StateListDrawable states=new StateListDrawable();
        states.addState(new int[]{android.R.attr.state_focused},focus);
        states.addState(new int[]{},face);
        RippleDrawable ripple=new RippleDrawable(ColorStateList.valueOf((fg & 0xffffff)|0x32000000),states,null);
        return new InsetDrawable(ripple,dp(horizontal),dp(vertical),dp(horizontal),dp(vertical));
    }
    Glyph icon(Mark mark,int color,int size){return mark==null?null:new Glyph(mark,color,dp(size));}

    void decorate(TextView view, Mark start, Mark end, int color){
        view.setCompoundDrawables(icon(start,color,16),null,icon(end,sub,16),null);
        view.setCompoundDrawablePadding(dp(7));
    }
    void style(Button b,boolean primary){
        boolean enabled=b.isEnabled();
        b.setTextColor(primary?(enabled?on:muted):fg);
        int inset=b.getMinimumHeight()>dp(48)?4:6;
        int side=b instanceof Action && ((Action)b).onlyIcon?inset:0;
        b.setBackground(tap(primary?(enabled?accent:line):input,primary && enabled?accent:rim,9,side,inset));
        // Setting an InsetDrawable replaces TextView padding, including on state changes.
        if(b instanceof Action)((Action)b).contentPadding();
        else b.setPadding(dp(11),0,dp(11),0);
        b.setAlpha(enabled || primary?1f:.55f);
    }
    Button row(String title,Mark start,Mark end,Runnable click){
        Button b=new Button(context);
        b.setText(title);b.setTextSize(14);b.setAllCaps(false);
        b.setMinHeight(dp(48));b.setMinimumHeight(dp(48));
        b.setGravity(Gravity.START|Gravity.CENTER_VERTICAL);
        b.setTypeface(Typeface.create("sans-serif",Typeface.NORMAL));
        b.setOnClickListener(v->click.run());
        decorate(b,start,end,fg);
        style(b,false);
        return b;
    }
    // Android normally pins a compound drawable to the left edge of a wide button.
    // Move the icon and the text together, including when the action label changes.
    final class Action extends Button {
        private Glyph glyph;
        private Mark mark;
        private final boolean onlyIcon;
        private final Rect bounds=new Rect();

        Action(String label,Mark icon,boolean primary,Runnable click){
            super(context);
            onlyIcon=label==null;
            setMinWidth(dp(48));setMinimumWidth(dp(48));
            setMinHeight(dp(48));setMinimumHeight(dp(48));
            setAllCaps(false);setSingleLine();setHorizontallyScrolling(false);setEllipsize(TextUtils.TruncateAt.END);
            setGravity(Gravity.CENTER);setTextSize(14);
            setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
            setText(label);
            setOnClickListener(v->click.run());
            style(this,primary);
            setIcon(icon);
        }
        void setIcon(Mark value){
            if(glyph!=null && mark==value)return;
            mark=value;
            glyph=icon(value,getCurrentTextColor(),onlyIcon?18:16);
            contentPadding();
            invalidate();
        }
        void contentPadding(){
            int pad=onlyIcon?0:dp(11);
            setPadding(pad+(onlyIcon || glyph==null?0:dp(22)),0,pad,0);
        }
        @Override protected void onDraw(Canvas c){
            if(glyph!=null){
                int size=dp(onlyIcon?18:16);
                int x=(getWidth()-size)/2;
                if(!onlyIcon){
                    float width=getLayout().getLineWidth(0);
                    x=Math.round((getWidth()-width-dp(22))/2);
                }
                int y=(getHeight()-size)/2;
                glyph.color(getCurrentTextColor());
                x+=getScrollX();
                y+=getScrollY();
                glyph.setBounds(x,y,x+size,y+size);
                glyph.draw(c);
            }
            if(!onlyIcon){
                String s=getText().toString();
                getPaint().getTextBounds(s,0,s.length(),bounds);
                c.save();
                c.translate(0,(getHeight()-bounds.top-bounds.bottom)*.5f-getBaseline());
                super.onDraw(c);
                c.restore();
            }
        }
    }

    // Width follows the visible icon and label. All children share the remaining
    // space, so Transcript gets the same side padding as Video and Audio.
    final class FormatRow extends LinearLayout {
        FormatRow(){super(context);setBaselineAligned(false);}
        @Override protected void onMeasure(int widthSpec,int heightSpec){
            int width=MeasureSpec.getSize(widthSpec);
            int n=getChildCount();
            if(n==0){super.onMeasure(widthSpec,heightSpec);return;}
            int gap=dp(6),free=width-gap*(n-1);
            for(int i=0;i<n;i++)free-=((Format)getChildAt(i)).titleWidth();
            boolean stacked=free<dp(12)*n;
            int orientation=stacked?VERTICAL:HORIZONTAL;
            if(getOrientation()!=orientation)setOrientation(orientation);
            for(int i=0;i<n;i++){
                Format f=(Format)getChildAt(i);
                LayoutParams lp=(LayoutParams)f.getLayoutParams();
                lp.weight=0;
                lp.leftMargin=stacked||i==0?0:gap;
                lp.topMargin=stacked&&i>0?gap:0;
                lp.width=stacked?width:f.titleWidth()+(i+1)*free/n-i*free/n;
                lp.height=f.buttonHeight();
            }
            super.onMeasure(widthSpec,heightSpec);
        }
    }

    final class Format extends RadioButton {
        private final Paint title=new Paint(Paint.ANTI_ALIAS_FLAG),caption=new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Rect first=new Rect(),second=new Rect();
        private final String label;
        private String detail;
        private final Glyph icon;
        private final int side=dp(16),gap=dp(5);
        Format(String label,String detail,Mark mark,Runnable click){
            super(context);
            this.label=label;
            setButtonDrawable(null);setAllCaps(false);setIncludeFontPadding(false);
            setMinWidth(dp(48));setMinHeight(dp(54));setPadding(0,0,0,0);
            title.setTypeface(Typeface.create("sans-serif-medium",Typeface.NORMAL));
            title.setColor(fg);caption.setColor(sub);
            setTextSize(14);title.setTextSize(getTextSize());
            setTextSize(12);caption.setTextSize(getTextSize());
            title.getTextBounds(label,0,label.length(),first);
            icon=new Glyph(mark,fg,side);
            detail(detail);setOnClickListener(v->click.run());
        }
        void detail(String value){
            if(value.equals(detail))return;
            detail=value;
            caption.getTextBounds(value,0,value.length(),second);
            setText(label+"\n"+detail);
        }
        int titleWidth(){return side+gap+first.width();}
        int buttonHeight(){return Math.max(dp(56),Math.max(side,first.height())+second.height()+dp(24));}
        @Override protected void onDraw(Canvas c){
            int h=Math.max(first.height(),side),pad=Math.round((getHeight()-h-second.height())/3f);
            int x=Math.round((getWidth()-titleWidth())*.5f);
            int y=pad+(h-side)/2;
            icon.setBounds(x,y,x+side,y+side);
            icon.draw(c);
            c.drawText(label,x+side+gap-first.left,pad+(h-first.height())/2-first.top,title);
            c.drawText(detail,(getWidth()-second.width())*.5f-second.left,getHeight()-pad-second.bottom,caption);
        }
        void update(boolean checked,boolean available){
            setChecked(checked);
            setEnabled(available);
            setTextColor(fg);
            setBackground(tap(checked?selected:card,checked?sub:line,10,0,0));
            setAlpha(available?1f:.55f);
        }
    }
}
