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
            // Currently bundles prebuilt arm64-v8a libsc6531_android.so (NDK 27.2 / API 21+).
            // Add "armeabi-v7a" once NDK r25c + `rustup target add armv7-linux-androideabi` are installed.
            abiFilters += listOf("armeabi-v7a", "arm64-v8a")
        }
    }

    sourceSets {
        getByName("main") {
            // Reuse the prebuilt JNI library from android-app without copying or modifying android-app/.
            jniLibs.srcDirs("../../android-app/app/src/main/jniLibs")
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
