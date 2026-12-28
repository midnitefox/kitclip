package io.github.midnitefox.kitclip;

import android.content.Context;
import android.graphics.*;
import android.media.MediaPlayer;
import android.net.Uri;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.util.Locale;

final class Player extends FrameLayout {
    final ImageView poster;
    final TextureView surface;
    private static final class PlayOverlay extends View {
        private final Paint paint=new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path triangle=new Path();
        private final int bg,fg;
        private int state=1; // hidden, play, or buffering
        PlayOverlay(Context context,Controls ui){
            super(context);bg=ui.accent;fg=ui.on;
            triangle.moveTo(-5,-7.2f);triangle.lineTo(-5,7.2f);
            triangle.cubicTo(-5,8.5f,-4,9,-2.9f,8.35f);triangle.lineTo(9.1f,1.2f);
            triangle.cubicTo(10.2f,.6f,10.2f,-.6f,9.1f,-1.2f);triangle.lineTo(-2.9f,-8.35f);
            triangle.cubicTo(-4,-9,-5,-8.5f,-5,-7.2f);triangle.close();
        }
        void show(int next){if(state!=next){state=next;invalidate();}}
        @Override protected void onDraw(Canvas c){
            if(state==0)return;
            float scale=getResources().getDisplayMetrics().density;
            c.save();c.translate(getWidth()/2f,getHeight()/2f);c.scale(scale,scale);
            paint.setColor(bg);c.drawCircle(0,0,21,paint);
            paint.setColor(fg);
            if(state==1)c.drawPath(triangle,paint);
            else for(int x=-6;x<=6;x+=6)c.drawCircle(x,0,1.6f,paint);
            c.restore();
        }
    }
    private final PlayOverlay play;
    MediaPlayer media;
    Preview preview;
    Timeline timeline;
    final Runnable poll=new Runnable(){
        public void run(){
            if(media==null)return;
            if(media.getCurrentPosition()>=Math.round(timeline.end*1000)){stop();return;}
            postDelayed(this,30);
        }
    };
    Player(Context context,Controls ui){
        super(context);
        setBackgroundColor(0xff09090b);
        poster=new ImageView(context);poster.setScaleType(ImageView.ScaleType.FIT_CENTER);
        addView(poster,-1,-1);
        surface=new TextureView(context);surface.setOpaque(false);
        addView(surface,-1,-1);
        play=new PlayOverlay(context,ui);
        addView(play,-1,-1);
        setContentDescription("Play selection");setOnClickListener(v->{if(media==null)start();else stop();});
    }
    private void fit(View v,int w,int h){
        if(w<=0||h<=0||getWidth()<=0)return;
        float scale=Math.min(getWidth()/(float)w,getHeight()/(float)h);
        int width=Math.round(w*scale),height=Math.round(h*scale);
        if(v.getLayoutParams().width!=width||v.getLayoutParams().height!=height)
            v.setLayoutParams(new LayoutParams(width,height,Gravity.CENTER));
    }
    @Override protected void onSizeChanged(int w,int h,int ow,int oh){post(this::drawStill);}
    void drawStill(){
        if(preview==null||media!=null)return;
        Bitmap b=preview.poster;
        if(b!=null){poster.setImageBitmap(b);fit(poster,b.getWidth(),b.getHeight());}
        play.show(timeline.dragging?0:b==null&&!preview.ready?2:1);
    }
    void start(){
        if(preview==null||!surface.isAvailable())return;
        try{
            MediaPlayer p=new MediaPlayer();media=p;
            Surface s=new Surface(surface.getSurfaceTexture());
            p.setSurface(s);s.release();
            File path=preview.info.preview;
            if(path!=null)p.setDataSource(path.getPath());
            else if(preview.remote.isEmpty()){error();return;}
            else p.setDataSource(getContext(),Uri.parse(preview.remote));
            play.show(2);
            p.setOnErrorListener((mp,a,b)->{if(media==mp)error();return true;});
            p.setOnCompletionListener(mp->{if(media==mp)stop();});
            p.setOnPreparedListener(mp->{
                if(media!=mp)return;
                fit(surface,mp.getVideoWidth(),mp.getVideoHeight());
                mp.setOnSeekCompleteListener(seek->{
                    if(media!=seek)return;
                    surface.setAlpha(1);play.show(0);setContentDescription("Stop preview");
                    seek.start();post(poll);
                });
                mp.seekTo(Math.round(timeline.start*1000),MediaPlayer.SEEK_CLOSEST);
            });
            p.prepareAsync();
        }catch(Exception ex){error();}
    }
    void error(){stop();Toast.makeText(getContext(),"Playback unavailable for this stream.",Toast.LENGTH_SHORT).show();}
    void stop(){
        removeCallbacks(poll);
        if(media!=null){MediaPlayer p=media;media=null;p.release();}
        surface.setAlpha(0);setContentDescription("Play selection");drawStill();
    }
    @Override protected void onDetachedFromWindow(){stop();super.onDetachedFromWindow();}
}
