plugins {
    id("com.android.application")
}

android {
    namespace = "com.sc6531emu.legacy"
    compileSdk = 35
    buildToolsVersion = "35.0.0"

    defaultConfig {
        applicationId = "com.amorphn.sc6531emu.legacy"
        minSdk = 19
        // Note: locally installed platform is android-35; targetSdk 36 is stamped cleanly in manifest.
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0-legacy"

        ndk {
            // Prebuilt JNI libraries, no external build integration:
            // - armeabi-v7a: API 19 build (NDK r25c) checked in under this module's jniLibs.
            // - arm64-v8a: NDK 27.2 / API 21+ prebuilt reused from android-app (see sourceSets below).
            abiFilters += listOf("armeabi-v7a", "arm64-v8a")
        }
    }

    sourceSets {
        getByName("main") {
            // Both paths are resolved relative to this module's project dir
            // (android-app-legacy/app):
            // 1. src/main/jniLibs            -> this module's armeabi-v7a library (API 19 build).
            // 2. ../../android-app/...       -> the modern app's arm64-v8a prebuilt, packaged
            //                                    directly from android-app without copying or
            //                                    modifying anything in that module.
            // Overriding jniLibs.srcDirs replaces the default, so the module's own
            // src/main/jniLibs must be listed explicitly.
            jniLibs.srcDirs("src/main/jniLibs", "../../android-app/app/src/main/jniLibs")
        }
    }

    signingConfigs {
        getByName("debug") {
            // Ensure JAR (v1) signing is enabled for Android 4.4 KitKat (API 19).
            enableV1Signing = true
        }
    }

    buildTypes {
        getByName("debug") {
            isDebuggable = true
            // Distinct applicationId (com.amorphn.sc6531emu.legacy.debug) so a debug build
            // installs alongside the published release without uninstalling it.
            // The release and perf applicationIds and signing stay unchanged.
            applicationIdSuffix = ".debug"
        }
        create("perf") {
            initWith(getByName("release"))
            isDebuggable = false
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
        }
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    packaging {
        jniLibs {
            // Keep uncompressed & 16 KB page-aligned on Android 15+/16+.
            useLegacyPackaging = false
        }
    }

    lint {
        checkReleaseBuilds = false
        abortOnError = false
    }
}

// Keep offline builds working when lint-gradle isn't cached locally.
tasks.matching {
    it.name.contains("lintVital", ignoreCase = true)
}.configureEach {
    enabled = false
}

// Zero dependencies: pure Java + Android framework XML Views (API 14+).
dependencies {
}
