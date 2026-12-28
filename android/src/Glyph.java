package io.github.midnitefox.kitclip;

import android.graphics.*;
import android.graphics.drawable.Drawable;

// Draw the small line icons in the current control color at the device density.
final class Glyph extends Drawable {
    enum Mark { FILM, HEADPHONES, DOCUMENT, GEAR, MOON, SUN, FOLDER, LINK, PASTE, RESET, CUT, DOWN, NEXT, SLIDERS,
                DOWNLOAD, CANCEL, OPEN, SHARE, CHECK }
    private final Mark mark;
    private final Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path=new Path();

    Glyph(Mark mark,int color,int size){
        this.mark=mark;
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeJoin(Paint.Join.ROUND);
        p.setStrokeCap(Paint.Cap.ROUND);
        p.setColor(color);
        p.setStrokeWidth(1.75f);
        setBounds(0,0,size,size);
    }
    void color(int value){p.setColor(value);}
    @Override public int getOpacity(){return PixelFormat.TRANSLUCENT;}
    @Override public void setAlpha(int a){p.setAlpha(a);}
    @Override public void setColorFilter(ColorFilter filter){p.setColorFilter(filter);}

    @Override public void draw(Canvas c){
        Rect b=getBounds();
        c.save();
        c.translate(b.left,b.top);
        c.scale(b.width()/24f,b.height()/24f);
        path.rewind();
        switch(mark){
            case FILM:
                c.drawRoundRect(1.5f,3,22.5f,21,3,3,p);
                for(float x:new float[]{6.5f,17.5f})c.drawLine(x,3,x,21,p);
                for(int y=9;y<=15;y+=6){c.drawLine(2,y,6,y,p);c.drawLine(18,y,22,y,p);}
                break;
            case HEADPHONES:
                c.drawArc(2,2,22,22,180,180,false,p);
                c.drawRoundRect(2,12,8,21,2,2,p);c.drawRoundRect(16,12,22,21,2,2,p);
                break;
            case DOCUMENT:
                path.moveTo(4.5f,2);path.lineTo(13,2);path.lineTo(19.5f,8);path.lineTo(19.5f,22);
                path.lineTo(4.5f,22);path.close();c.drawPath(path,p);
                c.drawLine(13,2,13,8,p);c.drawLine(13,8,19,8,p);
                c.drawLine(8,12,16,12,p);c.drawLine(8,16,14,16,p);break;
            case GEAR:
                for(int i=0;i<40;i++){
                    double a=i*Math.PI/20;
                    double r=(i%5==0 || i%5==1)?10:7.9;
                    float x=12+(float)(r*Math.cos(a)),y=12+(float)(r*Math.sin(a));
                    if(i==0)path.moveTo(x,y);else path.lineTo(x,y);
                }
                path.close();c.drawCircle(12,12,3.2f,p);break;
            case MOON:
                path.moveTo(20.8f,14);path.cubicTo(14,16.3f,7.7f,10,10,3.2f);
                path.cubicTo(1,5,1,17.6f,9,20.3f);path.cubicTo(14.2f,22,19.6f,19,20.8f,14);break;
            case SUN:
                c.drawCircle(12,12,4.3f,p);
                for(int i=0;i<8;i++){c.drawLine(12,2,12,4.2f,p);c.rotate(45,12,12);}break;
            case FOLDER:
                path.moveTo(2,6);path.quadTo(2,4,4,4);path.lineTo(9,4);path.lineTo(12,7);
                path.lineTo(20,7);path.quadTo(22,7,22,9);path.lineTo(22,18);
                path.quadTo(22,20,20,20);path.lineTo(4,20);path.quadTo(2,20,2,18);path.close();break;
            case LINK:
                c.drawLine(8,12,16,12,p);
                for(int i=0;i<2;i++){
                    path.moveTo(10,7);path.lineTo(7,7);path.cubicTo(.5f,7,.5f,17,7,17);path.lineTo(10,17);
                    c.drawPath(path,p);path.rewind();c.rotate(180,12,12);
                }break;
            case PASTE:
                c.drawRoundRect(8,2,16,6,1.4f,1.4f,p);
                path.moveTo(8,4);path.lineTo(6,4);path.quadTo(4,4,4,6);path.lineTo(4,18);
                path.quadTo(4,20,6,20);path.lineTo(8,20);
                path.moveTo(16,4);path.quadTo(19,4,19,6);path.lineTo(19,7);
                c.drawRoundRect(11,10,21,22,1.6f,1.6f,p);break;
            case RESET:
                path.moveTo(3,4);path.lineTo(3,10);path.lineTo(9,10);
                path.moveTo(3,10);path.lineTo(7,6);path.cubicTo(16,-2,27,12,17,19);
                path.quadTo(10,23,5,17);break;
            case CUT:
                c.drawCircle(6,18,3,p);c.drawCircle(18,18,3,p);
                c.drawLine(8,15.7f,19,3,p);c.drawLine(5,3,16,15.7f,p);break;
            case DOWN:
                path.moveTo(6,9);path.lineTo(12,15);path.lineTo(18,9);break;
            case NEXT:
                path.moveTo(9,6);path.lineTo(15,12);path.lineTo(9,18);break;
            case SLIDERS:
                for(int i=0;i<2;i++){
                    c.drawLine(2,7,6,7,p);c.drawCircle(8.5f,7,2.5f,p);
                    c.drawLine(11,7,22,7,p);c.rotate(180,12,12);
                }break;
            case DOWNLOAD:
                path.moveTo(12,3);path.lineTo(12,16);
                path.moveTo(6,11);path.lineTo(12,17);path.lineTo(18,11);
                c.drawLine(4,21,20,21,p);break;
            case CANCEL:
                c.drawLine(6,6,18,18,p);c.drawLine(6,18,18,6,p);break;
            case OPEN:
                path.moveTo(11,4);path.lineTo(4,4);path.lineTo(4,20);path.lineTo(20,20);path.lineTo(20,13);
                path.moveTo(14,3);path.lineTo(21,3);path.lineTo(21,10);c.drawLine(10,14,21,3,p);break;
            case SHARE:
                c.drawCircle(5,12,2.8f,p);c.drawCircle(18,5,2.8f,p);c.drawCircle(18,19,2.8f,p);
                c.drawLine(7.5f,10.7f,15.5f,6.3f,p);c.drawLine(7.5f,13.3f,15.5f,17.7f,p);break;
            case CHECK:
                path.moveTo(4,12);path.lineTo(9,17);path.lineTo(20,6);break;
        }
        c.drawPath(path,p);
        c.restore();
    }
}
