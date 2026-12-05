plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

apply(from = "sync-editor-assets.gradle.kts")

// 版本号与构建号: 与 macOS/Windows 一致,versionCode 取 git 提交数(单调递增,
// 保证覆盖安装可升级),允许 MARKLEAF_BUILD 覆盖(CI 浅克隆时可能取不到)。
// versionName 与桌面端产品版本保持一致。
fun markleafBuildNumber(): Int {
    val fromEnv = System.getenv("MARKLEAF_BUILD")?.trim()?.toIntOrNull()
    if (fromEnv != null && fromEnv > 0) return fromEnv
    val root = rootProject.projectDir.parentFile.parentFile // apps/android -> 仓库根
    return try {
        val process = ProcessBuilder("git", "-C", root.absolutePath, "rev-list", "--count", "HEAD")
            .redirectErrorStream(true)
            .start()
        val output = process.inputStream.bufferedReader().use { it.readText() }.trim()
        process.waitFor()
        output.toIntOrNull()?.takeIf { it > 0 } ?: 1
    } catch (_: Exception) {
        1
    }
}

android {
    namespace = "com.markleaf.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.markleaf.app"
        minSdk = 26
        targetSdk = 36
        versionCode = markleafBuildNumber()
        versionName = "1.7.10"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
    }
    sourceSets {
        // editor-web dist 经 sync-editor-assets 同步到 generated/editorAssets
        getByName("main").assets.srcDir(layout.buildDirectory.dir("generated/editorAssets"))
        // editorAssets 目录下已含 editor/ 命名空间（loadUrl: file:///android_asset/editor/index.html）
    }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
        }
    }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.8.7")
    implementation("androidx.datastore:datastore-preferences:1.1.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("androidx.test:core:1.6.1")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.9.0")
}

// iCloud「桌面与文稿」同步会在 build/ 中制造 "xxx 2.xml" 式冲突副本，
// Android 资源任务对文件名做校验会直接失败；资源任务执行前先清掉这类副本。
val stripSyncDuplicates = tasks.register("stripSyncDuplicates") {
    doLast {
        val root = layout.buildDirectory.get().asFile
        root.walkTopDown()
            .filter { it.isFile && it.name.matches(Regex(".* \\d+(\\.[^.]+)?")) }
            .forEach { file ->
                file.delete()
                logger.lifecycle("已删除同步冲突副本: ${file.relativeTo(root)}")
            }
    }
}
tasks.matching { it.name.startsWith("parse") && it.name.contains("Resources") }.configureEach {
    dependsOn(stripSyncDuplicates)
}
