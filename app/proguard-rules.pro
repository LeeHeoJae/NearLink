# NearLink release shrinking rules.
# Components declared in AndroidManifest.xml are kept automatically by the AGP defaults.
# Keep line numbers so crash reports from release builds stay readable.
-keepattributes SourceFile,LineNumberTable
-renamesourcefileattribute SourceFile

# Release builds drop verbose, info and debug logs. They carry battery values and GATT traffic that
# only matter while diagnosing; warnings and errors stay. Use a debug build to collect diagnostics.
-assumenosideeffects class android.util.Log {
    public static int v(...);
    public static int d(...);
    public static int i(...);
}
