# okhttp ships its own rules; nothing else uses reflection.
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
# Ferry's native part calls and is found by these names.
-keep class com.hafij.harborfiles.FerryNative { *; }
-keep interface com.hafij.harborfiles.FerryNative$Sink { *; }
-keepclassmembers class * implements com.hafij.harborfiles.FerryNative$Sink { void onEvent(java.lang.String); }
