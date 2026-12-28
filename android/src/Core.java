package io.github.midnitefox.kitclip;

final class Core {
    static { System.loadLibrary("kitclip"); }
    static native String paste(String text);
    static native float[] bars(float[] values,int count);
    static native String time(double seconds);
    static native double parse(String value);
    static native double marker(boolean first, double value, double other, double duration);
}
