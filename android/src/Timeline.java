package io.github.midnitefox.kitclip;

import android.graphics.*;
import android.view.*;
import android.content.Context;

final class Timeline extends View {
    private final Paint ink = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final int accent, card, line;
    private final float unit;
    private final Runnable changed;
    double start, end, duration;
    boolean left,dragging;
    Preview preview;
    Runnable seek;

    Timeline(Context context,int accent,int card,int line,Runnable changed){
        super(context);this.accent=accent;this.card=card;this.line=line;this.changed=changed;
        unit=getResources().getDisplayMetrics().density;
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }
    void reset(double seconds){
        duration=seconds;start=0;end=seconds;
        changed.run();invalidate();
    }
    boolean clipped(){return start>0 || end<duration;}
    void move(boolean first,double t){
        if(duration<=0||!Double.isFinite(t))return;
        double pos=Core.marker(first,t,first?end:start,duration);
        if(first)start=pos;else end=pos;
        left=first;
        changed.run();invalidate();
        if(seek!=null)seek.run();
    }
    void jump(double peak){
        double len=clipped()?end-start:Math.min(30,duration);
        double at=Math.max(0,Math.min(duration-len,peak-len/2));
        start=at;move(false,at+len);move(true,start);
    }
    private float x(double t){return 16*unit+(getWidth()-32*unit)*(float)(t/duration);}
    @Override protected void onDraw(Canvas c){
        if(duration<=0)return;
        float a=x(start),b=x(end),l=x(0),r=x(duration),y=40*unit,z=getHeight()-6*unit;
        ink.setStyle(Paint.Style.FILL);ink.setColor(line);
        if(preview!=null&&preview.info.audio){
            float center=Math.round(19*unit)+.5f;
            ink.setStrokeWidth(1);ink.setAntiAlias(false);
            ink.setColor(line);c.drawLine(l,center,r,center,ink);
            float[] samples=preview.levels;
            int n=(int)(r-l)/2;
            if(samples!=null&&samples.length>0)for(int i=0;i<n;i++){
                int start=i*samples.length/n,end=Math.max(start+1,(i+1)*samples.length/n);
                float value=0;
                for(int j=start;j<end;j++)value=Math.max(value,samples[j]);
                int h=Math.round(value*16*unit*preview.reveal);
                if(h==0)continue;
                float px=Math.round(l)+2*i;
                ink.setColor(accent);ink.setAlpha(px<a||px>b?135:245);
                c.drawRect(px,center-h-.5f,px+1,center+h+.5f,ink);
            }
            ink.setAntiAlias(true);
        }
        ink.setColor(line);c.drawRoundRect(l,y,r,z,6*unit,6*unit,ink);
        float w=(r-l)/12;
        for(int i=0;i<12;i++){
            Bitmap tile=preview==null?null:preview.tiles[i];
            float px=l+w*i;
            if(tile!=null){
                c.save();c.clipRect(px,y,px+w+1,z);c.translate(px+w/2,(y+z)/2);
                float s=Math.max(w/tile.getWidth(),(z-y)/tile.getHeight());
                c.scale(s,s);c.drawBitmap(tile,-tile.getWidth()/2f,-tile.getHeight()/2f,null);c.restore();
            }else{
                ink.setColor(card);c.drawRect(px,y,px+unit,z,ink);
            }
        }
        ink.setColor(0xaa000000);c.drawRect(l,y,a,z,ink);c.drawRect(b,y,r,z,ink);
        ink.setColor(accent);c.drawRect(a,y,b,y+2*unit,ink);c.drawRect(a,z-2*unit,b,z,ink);
        for(float marker:new float[]{a,b}){
            ink.setColor(accent);c.drawRoundRect(marker-6*unit,y,marker+6*unit,z,4*unit,4*unit,ink);
            ink.setColor(card);c.drawRect(marker-unit,(y+z)/2-8*unit,marker+unit,(y+z)/2+8*unit,ink);
        }
    }
    @Override public boolean onTouchEvent(MotionEvent event){
        if(!isEnabled()||duration<=0)return false;
        float px=event.getX();
        double at=(px-16*unit)/(getWidth()-32*unit)*duration;
        int type=event.getActionMasked();
        if(type==MotionEvent.ACTION_DOWN){
            left=px<(x(start)+x(end))/2;
            dragging=true;
            getParent().requestDisallowInterceptTouchEvent(true);
        }else if(type==MotionEvent.ACTION_UP||type==MotionEvent.ACTION_CANCEL){
            dragging=false;getParent().requestDisallowInterceptTouchEvent(false);
            if(type==MotionEvent.ACTION_CANCEL){invalidate();return true;}
            performClick();
        }else if(type!=MotionEvent.ACTION_MOVE)return true;
        move(left,at);
        return true;
    }
    @Override public boolean performClick() {
        super.performClick();
        return true;
    }
}
