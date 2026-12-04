package dev.apkreplay;

/** A JVM runner for the pure Java calculation. This class stays outside the APK. */
public final class ProbeReference {
    public static void main(String[] args) {
        System.out.println(CounterActivity.probe());
    }
}
