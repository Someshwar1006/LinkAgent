import java.util.Properties

plugins { id("com.android.application") version "9.5.3" }

// Made by tools/build-app.sh on first use, never committed.
val signing = Properties().apply {
    val f = rootProject.file("../keys/android.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

android {
    namespace = "app.linkagent"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    defaultConfig {
        applicationId = "app.linkagent"
        minSdk = 30
        targetSdk = 36
        versionCode = 10
        versionName = "0.10"
    }
    signingConfigs {
        create("own") {
            storeFile = rootProject.file("../keys/android.keystore")
            storePassword = signing.getProperty("password")
            keyAlias = "linkagent"
            keyPassword = signing.getProperty("password")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.getByName("own")
        }
        debug { signingConfig = signingConfigs.getByName("own") }
    }
    lint { checkReleaseBuilds = false }
}

dependencies {
    // Reads the pairing QR code. Has no dependencies of its own.
    implementation("com.google.zxing:core:3.6.0")
    // Push wake-ups through Play Services without a Firebase project or Google's library and its usage reporting.
    implementation("org.unifiedpush.android:embedded-fcm-distributor:3.1.0")
}
