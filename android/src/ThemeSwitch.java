package io.github.midnitefox.kitclip;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.*;
import android.view.*;
import android.widget.CompoundButton;
import android.widget.Switch;

/** One accessible switch. Both the thumb and the recessed hint toggle the mode. */
final class ThemeSwitch extends CompoundButton {
    private final float unit;
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Glyph moon,sun;
    private static final float TRAVEL_DP=34f;
    private final Controls ui;
    private final Path symbol=new Path(),shadow=new Path();
    private final int slop;
    private float start,position;
    private boolean dragging;
    private ValueAnimator animator;

    ThemeSwitch(Context context, boolean light, Controls ui){
        super(context);
        this.ui=ui;
        unit=getResources().getDisplayMetrics().density;
        moon=new Glyph(Glyph.Mark.MOON,ui.sub,0);
        sun=new Glyph(Glyph.Mark.SUN,ui.sub,0);
        slop=ViewConfiguration.get(context).getScaledTouchSlop();
        setButtonDrawable(null);
        setBackground(null);
        setChecked(light);
        setContentDescription("Light theme");
        setFocusable(true);
        position=light?1:0;
    }

    @Override public CharSequence getAccessibilityClassName(){return Switch.class.getName();}

    float position(){return position;}
    void slideFrom(float previous){
        float end=isChecked()?1:0;
        if(animator!=null)animator.cancel();
        if(previous==end || !ValueAnimator.areAnimatorsEnabled()){
            position=end;invalidate();return;
        }
        position=previous;
        animator=ValueAnimator.ofFloat(previous,end);
        animator.setDuration(205);
        animator.addUpdateListener(a->{position=(float)a.getAnimatedValue(); invalidate();});
        animator.start();
    }

    // One symbol travels with the thumb. The cutout recedes as the sun gains rays.
    private void drawSymbol(Canvas c,float cx,float cy){
        c.save();
        c.translate(cx,cy);
        c.scale(unit,unit);
        float p=position;
        float radius=7.2f-3.6f*p;
        paint.setColor(ui.on);
        symbol.rewind();
        symbol.addCircle(0,0,radius,Path.Direction.CW);
        if(p<.6f){
            shadow.rewind();
            float offset=3.25f+7*p;
            shadow.addCircle(offset,-offset,radius-.3f,Path.Direction.CW);
            symbol.op(shadow,Path.Op.DIFFERENCE);
        }
        c.drawPath(symbol,paint);
        if(p>.55f){
            float rays=(p-.55f)/.45f;
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeWidth(1.6f*rays);
            c.rotate((1-rays)*-32);
            for(int i=0;i<8;i++){
                c.drawLine(0,-6,0,-6-2.1f*rays,paint);
                c.rotate(45);
            }
        }
        c.restore();
    }

    @Override protected void onDraw(Canvas c){
        float x=getWidth()/2f,y=getHeight()/2f;
        float dx=TRAVEL_DP*unit/2;
        float halfWidth=dx+18*unit,radius=18*unit;
        float edge=(isFocused() || isPressed()?1.25f:.75f)*unit;
        paint.setColor(isFocused() || isPressed()?ui.accent:ui.rim);
        c.drawRoundRect(x-halfWidth,y-radius,x+halfWidth,y+radius,radius,radius,paint);
        paint.setColor(ui.input);
        c.drawRoundRect(x-halfWidth+edge,y-radius+edge,x+halfWidth-edge,y+radius-edge,
                radius-edge,radius-edge,paint);

        float center=x+(2*position-1)*dx;
        float hintX=position<.5f?x+dx:x-dx;
        float opacity=Math.min(1,(Math.abs(hintX-center)/unit-22)/12);
        if(opacity>0){
            Glyph hint=position<.5f?sun:moon;
            int s=Math.round(7.5f*unit),mid=Math.round(y),side=Math.round(hintX);
            hint.setBounds(side-s,mid-s,side+s,mid+s);
            hint.setAlpha(Math.round(205*opacity));
            hint.draw(c);
        }
        paint.setColor(ui.accent);
        c.drawCircle(center,y,(isPressed()?15:14)*unit,paint);
        drawSymbol(c,center,y);
    }

    @Override public boolean onTouchEvent(MotionEvent e){
        if(!isEnabled())return false;
        float x=e.getX();
        switch(e.getActionMasked()){
            case MotionEvent.ACTION_DOWN:
                if(animator!=null)animator.cancel();
                dragging=false;start=x;setPressed(true);return true;
            case MotionEvent.ACTION_MOVE:
                if(Math.abs(x-start)>slop)dragging=true;
                if(dragging){
                    position=Math.max(0,Math.min(1,.5f+(x-getWidth()/2f)/(TRAVEL_DP*unit)));
                    invalidate();
                }
                return true;
            case MotionEvent.ACTION_UP:
                setPressed(false);
                if(e.getY()>=-slop && e.getY()<getHeight()+slop){
                    boolean target=dragging?x>=getWidth()/2f:!isChecked();
                    if(target!=isChecked()){performClick();return true;}
                }
                slideFrom(position);return true;
            case MotionEvent.ACTION_CANCEL:
                setPressed(false);slideFrom(position);return true;
            default: return true;
        }
    }

    @Override protected void onDetachedFromWindow(){
        if(animator!=null)animator.cancel();
        super.onDetachedFromWindow();
    }
}
