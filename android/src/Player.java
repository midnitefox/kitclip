package io.github.midnitefox.kitclip;

import android.content.Context;
import android.graphics.*;
import android.media.MediaPlayer;
import android.net.Uri;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.util.Locale;

// A TextureView lets the clip preview rotate without changing device orientation.
final class Player extends FrameLayout {
    final ImageView poster;
    final TextureView surface;
    final TextView play;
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
    Player(Context context){
        super(context);
        setBackgroundColor(0xff09090b);
        poster=new ImageView(context);poster.setScaleType(ImageView.ScaleType.FIT_CENTER);
        addView(poster,-1,-1);
        surface=new TextureView(context);surface.setOpaque(false);
        addView(surface,-1,-1);
        play=new TextView(context);play.setTextSize(22);play.setTextColor(0xffffffff);
        play.setGravity(Gravity.CENTER);play.setText("▶");
        play.setShadowLayer(6,0,1,0xff000000);
        addView(play,-1,-1);
        setContentDescription("Play selection");setOnClickListener(v->{if(media==null)start();else stop();});
    }
    private void fit(View v,int w,int h){
        if(w<=0||h<=0||getWidth()<=0)return;
        boolean swap=timeline.rotation%180==90;
        float scale=Math.min(getWidth()/(float)(swap?h:w),getHeight()/(float)(swap?w:h));
        v.setRotation(timeline.rotation);
        int width=Math.round(w*scale),height=Math.round(h*scale);
        if(v.getLayoutParams().width!=width||v.getLayoutParams().height!=height)
            v.setLayoutParams(new LayoutParams(width,height,Gravity.CENTER));
    }
    @Override protected void onSizeChanged(int w,int h,int ow,int oh){post(this::drawStill);}
    void drawStill(){
        if(preview==null||media!=null)return;
        Bitmap b=preview.poster;
        if(b!=null){poster.setImageBitmap(b);fit(poster,b.getWidth(),b.getHeight());}
        play.setText(timeline.dragging?"":b==null&&!preview.ready?"…":"▶");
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
            play.setText("…");
            p.setOnErrorListener((mp,a,b)->{if(media==mp)error();return true;});
            p.setOnCompletionListener(mp->{if(media==mp)stop();});
            p.setOnPreparedListener(mp->{
                if(media!=mp)return;
                fit(surface,mp.getVideoWidth(),mp.getVideoHeight());
                mp.setOnSeekCompleteListener(seek->{
                    if(media!=seek)return;
                    surface.setAlpha(1);play.setText("");setContentDescription("Stop preview");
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
