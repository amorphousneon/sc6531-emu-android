# Keep JNI native bridge methods intact if R8/ProGuard is enabled later.
-keep class com.sc6531emu.NativeCore { native <methods>; }
