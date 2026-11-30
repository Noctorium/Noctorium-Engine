# Rust finds these by name, and NewPipe runs YouTube's player code in Rhino, which works by reflection.
-keep class app.noctorium.engine.Native { *; }
-keep class org.mozilla.javascript.** { *; }
-keep class org.mozilla.classfile.ClassFileWriter
-dontwarn org.mozilla.javascript.**
-dontwarn java.beans.**
-dontwarn javax.script.**
