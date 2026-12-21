plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.umbender.draw"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.umbender.draw"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "2.0.2"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }
}
