package io.github.midnitefox.kitclip;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.*;
import android.view.*;
import android.widget.CompoundButton;
import android.widget.Switch;

/** One continuous 100 x 48 dp target, including both icons. Checked means light. */
final class ThemeSwitch extends CompoundButton {
    private final float unit;
    private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Glyph moon,sun;
    private final int rim,field,accent;
    private final int slop;
    private float start,position;
    private boolean dragging;
    private ValueAnimator animator;

    ThemeSwitch(Context context, boolean light, int field, int rim, int fg, int muted, int accent){
        super(context);
        this.rim=rim;this.field=field;this.accent=accent;
        unit=getResources().getDisplayMetrics().density;
        moon=new Glyph(Glyph.Mark.MOON,light?muted:fg,0);
        sun=new Glyph(Glyph.Mark.SUN,light?fg:muted,0);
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
        animator.setDuration(155);
        animator.addUpdateListener(a->{position=(float)a.getAnimatedValue(); invalidate();});
        animator.start();
    }

    @Override protected void onDraw(Canvas c){
        float x=getWidth()/2f,y=getHeight()/2f;
        int s=Math.round(9*unit),middle=Math.round(y);
        int left=Math.round(x-38*unit),right=Math.round(x+38*unit);
        moon.setBounds(left-s,middle-s,left+s,middle+s);
        sun.setBounds(right-s,middle-s,right+s,middle+s);
        moon.draw(c);sun.draw(c);
        paint.setColor(isFocused() || isPressed()?accent:rim);
        c.drawRoundRect(x-22*unit,y-12*unit,x+22*unit,y+12*unit,12*unit,12*unit,paint);
        paint.setColor(field);
        c.drawRoundRect(x-21*unit,y-11*unit,x+21*unit,y+11*unit,11*unit,11*unit,paint);
        paint.setColor(accent);
        c.drawCircle(x+(position*2-1)*10*unit,y,(isPressed()?9:8)*unit,paint);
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
                if(dragging){position=Math.max(0,Math.min(1,.5f+(x-getWidth()/2f)/(20*unit))); invalidate();}
                return true;
            case MotionEvent.ACTION_UP:
                setPressed(false);
                if(e.getY()>=-slop && e.getY()<getHeight()+slop){
                    boolean target=(dragging || Math.abs(x-getWidth()/2f)>22*unit)
                            ? x>=getWidth()/2f:!isChecked();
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
