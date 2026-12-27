package io.github.midnitefox.kitclip;

final class Core {
    static { System.loadLibrary("kitclip"); }
    static native double[] snap(double total, boolean first, double at, double other, int preset);
    static native int[] fit(double width,double height);
    static native String paste(String text);
    static native String time(double seconds);
    static native double parse(String value);
    static native double marker(boolean first, double value, double other, double duration);
}
