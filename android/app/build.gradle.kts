import javax.inject.Inject

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Releases pass the version from the git tag, for example 0.1.0.
val appVersion = providers.environmentVariable("HAUSPOST_VERSION").getOrElse("0.0.0")
val versionParts = appVersion.split(".").map { it.toIntOrNull() ?: error("Version must look like 1.2.3, not $appVersion") }
require(versionParts.size == 3 && versionParts.drop(1).all { it < 1000 }) { "Version must look like 1.2.3, not $appVersion" }

android {
    namespace = "dev.hadenfeldt.hauspost"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    ndkVersion = "30.0.16248370"

    defaultConfig {
        // Permanent. Phones treat an app with another ID as a different app.
        applicationId = "dev.hadenfeldt.hauspost"
        minSdk = 29
        targetSdk = 37
        versionName = appVersion
        versionCode = maxOf(1, versionParts[0] * 1_000_000 + versionParts[1] * 1_000 + versionParts[2])
        ndk { abiFilters += Rust.targets.keys }
    }

    signingConfigs {
        create("release") {
            // Set by the release workflow. Without them a release build stays unsigned.
            System.getenv("HAUSPOST_KEYSTORE")?.let {
                storeFile = file(it)
                storePassword = System.getenv("HAUSPOST_KEYSTORE_PASSWORD")
                keyAlias = "hauspost"
                keyPassword = System.getenv("HAUSPOST_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        debug {
            applicationIdSuffix = ".debug" // installs next to a release, never over it
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs["release"].takeIf { it.storeFile != null }
        }
    }
    buildFeatures { compose = true }
    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            all {
                it.systemProperty("jna.library.path", rootDir.resolve("../core/target/debug").path)
                // Without these, an old result would be shown again after a change to the engine, or to the mail on the server.
                it.inputs.files(rootDir.resolve("../core/src"), rootDir.resolve("../core/bridge/src"), rootDir.resolve("../core/Cargo.lock"))
                val server = providers.environmentVariable("HAUSPOST_TEST_SERVER").isPresent
                it.outputs.upToDateWhen { !server }
                it.outputs.doNotCacheIf("uses a mail server") { server }
                it.systemProperty("robolectric.pixelCopyRenderMode", "hardware")
                it.systemProperty("roborazzi.test.record", "true")
                it.maxHeapSize = "2g"
                // The engine calls back into the first class loader that used it, and Robolectric makes several.
                it.forkEvery = 1
                it.maxParallelForks = 2
            }
        }
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.work:work-runtime:2.12.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    testImplementation(platform("androidx.compose:compose-bom:2026.12.00"))
    testImplementation("androidx.compose.ui:ui-test-junit4")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.18")
    testImplementation("io.github.takahirom.roborazzi:roborazzi:1.83.0")
    testImplementation("net.java.dev.jna:jna:5.19.1")
}

// ---- The mail engine, written in Rust ----

object Rust {
    val targets = mapOf("arm64-v8a" to "aarch64-linux-android", "x86_64" to "x86_64-linux-android")
}

abstract class BuildEngine : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Internal abstract val ndk: DirectoryProperty
    @get:Input abstract val ndkVersion: Property<String>
    @get:Input abstract val minSdk: Property<Int>
    @get:Input abstract val targets: MapProperty<String, String>
    @get:OutputDirectory abstract val output: DirectoryProperty
    @get:Inject abstract val exec: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @TaskAction
    fun build() {
        val host = if (System.getProperty("os.name").startsWith("Mac")) "darwin-x86_64" else "linux-x86_64"
        val bin = ndk.get().dir("toolchains/llvm/prebuilt/$host/bin").asFile
        targets.get().forEach { (abi, target) ->
            val clang = bin.resolve("$target${minSdk.get()}-clang").path
            val name = target.replace('-', '_')
            exec.exec {
                workingDir(workspace)
                environment("CARGO_TARGET_${name.uppercase()}_LINKER", clang)
                environment("CC_$name", clang)
                environment("AR_$name", bin.resolve("llvm-ar").path)
                commandLine("cargo", "build", "--locked", "--release", "-p", "hauspost-bridge", "--lib", "--target", target)
            }
            files.copy {
                from(workspace.file("target/$target/release/libhauspost.so"))
                into(output.dir(abi))
            }
        }
    }
}

abstract class GenerateBindings : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val workspace: DirectoryProperty
    @get:OutputDirectory abstract val output: DirectoryProperty
    @get:Inject abstract val exec: ExecOperations

    @TaskAction
    fun generate() {
        exec.exec {
            workingDir(workspace)
            commandLine("cargo", "build", "--locked", "-p", "hauspost-bridge", "--lib")
        }
        val extension = if (System.getProperty("os.name").startsWith("Mac")) "dylib" else "so"
        exec.exec {
            workingDir(workspace)
            commandLine(
                "cargo", "run", "--locked", "-p", "hauspost-bridge", "--features", "bindgen", "--bin", "bindgen", "--",
                "generate", "target/debug/libhauspost.$extension", "-l", "kotlin", "-n", "-o", output.get().asFile.path,
            )
        }
    }
}

val core = rootProject.layout.projectDirectory.dir("../core")
val coreSources = fileTree(core) {
    include("**/*.rs", "**/Cargo.toml", "Cargo.lock")
    exclude("target/**", "**/tests/**")
}

val generateBindings = tasks.register<GenerateBindings>("generateBindings") {
    sources.from(coreSources)
    workspace = core
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val buildEngine = tasks.register<BuildEngine>("build${name}Engine") {
            sources.from(coreSources)
            workspace = core
            ndk = sdkComponents.ndkDirectory
            ndkVersion = android.ndkVersion
            minSdk = variant.minSdk.apiLevel
            targets = Rust.targets
            mustRunAfter(generateBindings) // both use cargo
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(buildEngine, BuildEngine::output)
        variant.sources.kotlin?.addGeneratedSourceDirectory(generateBindings, GenerateBindings::output)
    }
}
