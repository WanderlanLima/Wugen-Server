plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "dev.ksnexus.rugenhost"
    compileSdk = 35

    defaultConfig {
        applicationId = "dev.ksnexus.rugenhost"
        minSdk = 29
        targetSdk = 35
        versionCode = 24
        versionName = "0.1.25"
        ndk { abiFilters += "arm64-v8a" }
        // off the main branch: another app, beside the published one
        val trial = System.getenv("WUGEN_TESTE") == "1"
        if (trial) applicationIdSuffix = ".teste"
        manifestPlaceholders["nome"] = if (trial) "Wugen Server Teste" else "@string/app_name"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }

    packaging {
        jniLibs {
            // The .so files are executables: they must exist on disk to be run
            useLegacyPackaging = true
            keepDebugSymbols += "**/*.so"
        }
    }
}

val nativeDir = layout.projectDirectory.dir("src/main/jniLibs/arm64-v8a")
val checkNative by tasks.registering {
    val files = listOf("librugen_server.so", "libcloudflared.so").map { nativeDir.file(it).asFile }
    doLast {
        files.forEach { check(it.isFile) { "missing ${it.name}: run scripts/build-native.sh first" } }
    }
}
tasks.named("preBuild") { dependsOn(checkNative) }
