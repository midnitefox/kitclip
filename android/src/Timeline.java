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
    private boolean left, dragging;

    Timeline(Context context, int accent, int card, int line, Runnable changed) {
        super(context);
        this.accent=accent; this.card=card; this.line=line; this.changed=changed;
        unit=getResources().getDisplayMetrics().density;
        // Both values also have individual, labelled native text fields.
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    void reset(double seconds) {
        duration=seconds;
        start=0;
        end=seconds;
        changed.run();
        invalidate();
    }

    boolean clipped() {return start>0 || end<duration;}

    void move(boolean first, double value) {
        if (duration<=0 || !Double.isFinite(value) || value<0) return;
        double pos=Core.marker(first,value,first?end:start,duration);
        if (first) start=pos; else end=pos;
        changed.run();
        invalidate();
    }

    private float x(double seconds) {
        return 16*unit+(getWidth()-32*unit)*(float)(seconds/duration);
    }

    @Override protected void onDraw(Canvas c) {
        if (duration<=0) return;
        float a=x(start), b=x(end), y=getHeight()*.46f;
        ink.setStrokeCap(Paint.Cap.ROUND);
        ink.setStrokeWidth(4*unit);
        ink.setColor(line);
        c.drawLine(x(0),y,x(duration),y,ink);
        ink.setColor(accent);
        c.drawLine(a,y,b,y,ink);
        ink.setStrokeWidth(unit);
        for (int i=0;i<=40;i++) {
            float pos=x(i*duration/40);
            ink.setColor(pos>=a && pos<=b?accent:line);
            c.drawLine(pos,y+13*unit,pos,y+(i%5==0?20:16)*unit,ink);
        }
        for (int i=0;i<2;i++) {
            float pos=i==0?a:b;
            float radius=unit*(dragging && left==(i==0)?11:9);
            ink.setColor(accent); c.drawCircle(pos,y,radius,ink);
            ink.setColor(card); c.drawCircle(pos,y,radius-3*unit,ink);
        }
    }

    @Override public boolean onTouchEvent(MotionEvent e) {
        if (!isEnabled() || duration<=0) return false;
        float pos=e.getX();
        switch(e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                left=pos<(x(start)+x(end))/2;
                dragging=true;
                getParent().requestDisallowInterceptTouchEvent(true);
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL:
                dragging=false;
                getParent().requestDisallowInterceptTouchEvent(false);
                invalidate();
                if (e.getActionMasked()==MotionEvent.ACTION_CANCEL) return true;
                performClick();
                break;
            case MotionEvent.ACTION_MOVE: break;
            default: return true;
        }
        move(left,Math.max(0,(pos-16*unit)/(getWidth()-32*unit))*duration);
        return true;
    }

    @Override public boolean performClick() {
        super.performClick();
        return true;
    }
}
